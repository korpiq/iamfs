#!/usr/bin/env bats

# ==============================================================================
# BATS Acceptance-Level Test Set: iamfs (Read-Only Baseline Mode)
# Reference Specification: Abstract Design Document v1.9.0
# Reference FUSE Rust Design: v2.1.0
# ==============================================================================
#
# DESCRIPTION:
#   This test suite provides black-box, implementation-agnostic VFS testing for
#   the read-only (ro) operational profile of the `iamfs` virtual filesystem.
#   It verifies directory layouts, relative symbolic link targets, GDPR-compliant
#   permissions, and the absolute enforcement of EROFS (Read-only file system)
#   for all mutating operations (mkdir, rmdir, write, symlink, unlink).
#
# RUNNING THE TESTS:
#   These tests run against the System Under Test (SUT) mounted on a temporary path.
#   To run, install BATS (Bash Automated Testing System) and execute:
#
#     export SUT_BIN="/path/to/compiled/iamfs"
#     export TEST_CONF="/path/to/test-iamfs.conf"
#     bats tests/acceptance/iamfs-read-only-tests.bats
#
# ==============================================================================

# Variables for mounting the SUT during setup
SUT_BIN="${SUT_BIN:-./target/release/iamfs}"
TEST_CONF="${TEST_CONF:-/etc/iamfs/iamfs.conf}"
MOUNT_POINT="/tmp/iamfs_ro_test_mount"
MOCK_UID=1001
MOCK_USERNAME="alice"
MOCK_GID=2001
MOCK_GROUPNAME="developers"

# Ensure clean mounting state before and after the suite
setup_file() {
    # 1. Sanity check: Ensure SUT binary is executable
    if [ ! -x "$SUT_BIN" ]; then
        echo "ERROR: System Under Test binary not found or not executable at: $SUT_BIN" >&2
        return 1
    fi

    # 2. Setup a pristine mount point
    mkdir -p "$MOUNT_POINT"
    if mountpoint -q "$MOUNT_POINT"; then
        fusermount -u -z "$MOUNT_POINT" || true
    fi

    # 3. Mount the SUT in dynamic read-only mode (-o ro,config=...)
    # The configuration file path is passed explicitly
    "$SUT_BIN" -o config="$TEST_CONF",allow_other,ro "$MOUNT_POINT" &
    
    # 4. Wait for the filesystem mount to activate (max 5 seconds)
    local retries=50
    while ! mountpoint -q "$MOUNT_POINT"; do
        sleep 0.1
        retries=$((retries - 1))
        if [ "$retries" -eq 0 ]; then
            echo "ERROR: Timeout waiting for iamfs to mount on $MOUNT_POINT" >&2
            return 1
        fi
    done
}

teardown_file() {
    # Forceful, lazy unmount to clean up the workspace
    if mountpoint -q "$MOUNT_POINT"; then
        fusermount -u -z "$MOUNT_POINT" || true
    fi
    rmdir "$MOUNT_POINT" 2>/dev/null || true
}


# ==============================================================================
# SECTION 1: GLOBAL NAMESPACE & LAYOUT CHECKS
# ==============================================================================

@test "1.1 Core static subdirectories and configuration files exist" {
    # Root VFS directories must be populated [v1.9.0 Section 2]
    [ -d "$MOUNT_POINT" ]
    [ -d "$MOUNT_POINT/users" ]
    [ -d "$MOUNT_POINT/users/by-id" ]
    [ -d "$MOUNT_POINT/users/by-name" ]
    [ -d "$MOUNT_POINT/groups" ]
    [ -d "$MOUNT_POINT/groups/by-id" ]
    [ -d "$MOUNT_POINT/groups/by-name" ]
    [ -d "$MOUNT_POINT/mac" ] # Reserved but unimplemented namespace [v1.9.0 Section 2]
}

@test "1.2 Collection-level YAML streams are exposed as regular files" {
    # Bulk serialization interfaces are regular files, not sockets [v1.9.0 Section 4]
    [ -f "$MOUNT_POINT/users/yaml" ]
    [ -f "$MOUNT_POINT/groups/yaml" ]
}

@test "1.3 Top-level index folders cannot be written to directly" {
    # Root namespace structure is immutable
    run mkdir "$MOUNT_POINT/new_dir"
    [ "$status" -ne 0 ]
    [[ "$output" =~ "Read-only file system" ]] || [ "$status" -eq 30 ] # 30 is EROFS exit status in standard shell operations
}


# ==============================================================================
# SECTION 2: GDPR-COMPLIANT PRIVACY BOUNDARIES & DEFAULT PERMISSIONS
# ==============================================================================

@test "2.1 User profile directory is owned by that user and restricted to owner (0500/0700)" {
    # Users directory permissions must map to secure defaults under GDPR [v1.9.0 Section 4]
    local user_dir="$MOUNT_POINT/users/by-id/$MOCK_UID"
    
    # Assert existence
    [ -d "$user_dir" ]
    
    # Stat-check owner-UID and permission bits
    local stat_out
    stat_out=$(stat -c "%u:%g:%a" "$user_dir")
    
    # The output format is UID:GID:OCTAL (e.g. 1001:2001:500)
    # Read-only defaults map the profile folder to 0500 [v1.9.0 Section 4]
    [[ "$stat_out" =~ ^${MOCK_UID}:[0-9]+:500$ ]] || [[ "$stat_out" =~ ^${MOCK_UID}:[0-9]+:700$ ]]
}

@test "2.2 User attribute files are owner-readable only (0400)" {
    # Personal info (username, shell, uid, gecos) must be restricted [v1.9.0 Section 4]
    local user_dir="$MOUNT_POINT/users/by-id/$MOCK_UID"
    
    local stat_username
    stat_username=$(stat -c "%u:%a" "$user_dir/username")
    [[ "$stat_username" =~ ^${MOCK_UID}:400$ ]]

    local stat_shell
    stat_shell=$(stat -c "%u:%a" "$user_dir/shell")
    [[ "$stat_shell" =~ ^${MOCK_UID}:400$ ]]
}

@test "2.3 Group directory is owned by root with self-group permissions (0550)" {
    # Group directories permit traversal by their own members [v1.9.0 Section 4]
    local group_dir="$MOUNT_POINT/groups/by-id/$MOCK_GID"
    
    [ -d "$group_dir" ]
    
    local stat_group
    stat_group=$(stat -c "%u:%g:%a" "$group_dir")
    
    # Owned by root (0), group mapped to self-gid, with 0550 permissions
    [[ "$stat_group" =~ ^0:${MOCK_GID}:550$ ]]
}

@test "2.4 Group members roster is root-only visible (0500) to prevent ledger harvesting" {
    # Restrict bulk membership lists under GDPR compliance rules [v1.9.0 Section 4]
    local members_dir="$MOUNT_POINT/groups/by-id/$MOCK_GID/members"
    
    [ -d "$members_dir" ]
    
    local stat_members
    stat_members=$(stat -c "%u:%g:%a" "$members_dir")
    
    # Owned by root:root (0:0) with permissions restricted to 0500 [v1.9.0 Section 4]
    [[ "$stat_members" =~ ^0:0:500$ ]] || [[ "$stat_members" =~ ^0:0:700$ ]]
}


# ==============================================================================
# SECTION 3: VIRTUAL SYMLINK SCHEMAS & RELATIVE TARGETS
# ==============================================================================

@test "3.1 Name-to-ID links under by-name/ use correct relative layout targets" {
    # Symbolic links under by-name must target relative index folders [v1.9.0 Section 3]
    local name_symlink="$MOUNT_POINT/users/by-name/$MOCK_USERNAME"
    
    [ -L "$name_symlink" ]
    
    local target
    target=$(readlink "$name_symlink")
    
    # Must resolve relatively to avoid mount point breaking [v1.9.0 Section 3]
    [ "$target" = "../by-id/$MOCK_UID" ]
}

@test "3.2 Group member symlinks point relatively to users index" {
    # Group membership mapping uses relative user lookups [v1.9.0 Section 3]
    local member_symlink="$MOUNT_POINT/groups/by-id/$MOCK_GID/members/$MOCK_USERNAME"
    
    [ -L "$member_symlink" ]
    
    local target
    target=$(readlink "$member_symlink")
    
    # Relative path validation matches the 4-level deep directory jump [v1.9.0 Section 3]
    [ "$target" = "../../../../users/by-id/$MOCK_UID" ]
}


# ==============================================================================
# SECTION 4: UNCONDITIONAL MUTATION PROTECTION (EROFS TESTS)
# ==============================================================================

@test "4.1 Creating user directories is blocked in read-only mode" {
    # Standard user creation is transactionally blocked at the VFS boundary [v1.9.0 Section 4]
    run mkdir "$MOUNT_POINT/users/by-id/1005"
    [ "$status" -ne 0 ]
    
    # Check that EROFS is reported
    [[ "$output" =~ "Read-only file system" ]] || [ "$status" -eq 30 ]
}

@test "4.2 Writing to attribute fields is blocked in read-only mode" {
    # Reject modifications to live system records
    run eval "echo '/bin/zsh' > $MOUNT_POINT/users/by-id/$MOCK_UID/shell"
    [ "$status" -ne 0 ]
    
    # VFS write boundary must throw a write block error
    [[ "$output" =~ "Read-only file system" ]] || [ "$status" -eq 1 ]
}

@test "4.3 Symbolic link addition inside group members is blocked in read-only mode" {
    # Membership manipulation is disallowed
    run ln -s "../../../../users/by-id/1002" "$MOUNT_POINT/groups/by-id/$MOCK_GID/members/bob"
    [ "$status" -ne 0 ]
    
    # Intercepted and rejected cleanly by the VFS pre-flight operational check [v1.9.0 Section 4]
    [[ "$output" =~ "Read-only file system" ]] || [ "$status" -eq 1 ]
}

@test "4.4 Attribute unlinking / clearing is blocked in read-only mode" {
    # Property truncation commands must fail
    run rm "$MOUNT_POINT/users/by-id/$MOCK_UID/shell"
    [ "$status" -ne 0 ]
    
    [[ "$output" =~ "Read-only file system" ]] || [ "$status" -eq 1 ]
}

@test "4.5 Bulk GECOS directory removal is blocked in read-only mode" {
    # Directory clearing primitives are blocked [v1.9.0 Section 4/5]
    run rmdir "$MOUNT_POINT/users/by-id/$MOCK_UID/gecos"
    [ "$status" -ne 0 ]
    
    [[ "$output" =~ "Read-only file system" ]] || [ "$status" -eq 1 ]
}


# ==============================================================================
# SECTION 5: READ-ONLY YAML STREAM VALIDATION
# ==============================================================================

@test "5.1 Reading the bulk users/yaml regular file yields valid multi-record YAML" {
    # Reading users/yaml generates mapping stream [v1.9.0 Section 4]
    [ -s "$MOUNT_POINT/users/yaml" ]
    
    # Basic parsing verification (each user contains a dash mapping in YAML)
    run grep -q "\- uid:" "$MOUNT_POINT/users/yaml"
    [ "$status" -eq 0 ]
}

@test "5.2 Reading a single user's yaml file returns a structured dictionary" {
    # Individual record YAML is accessible [v1.9.0 Section 4]
    local user_yaml="$MOUNT_POINT/users/by-id/$MOCK_UID/yaml"
    [ -s "$user_yaml" ]
    
    # Contains correct structured user metadata
    run grep -q "uid: \"$MOCK_UID\"" "$user_yaml"
    [ "$status" -eq 0 ]
    
    run grep -q "username: \"$MOCK_USERNAME\"" "$user_yaml"
    [ "$status" -eq 0 ]
}

@test "5.3 Writing bulk or record-level YAML is blocked in read-only mode" {
    # Rejects batch uploads
    run eval "echo 'username: charlie' > $MOUNT_POINT/users/yaml"
    [ "$status" -ne 0 ]
    [[ "$output" =~ "Read-only file system" ]] || [ "$status" -eq 1 ]

    # Rejects single patches
    run eval "echo 'shell: /bin/sh' > $MOUNT_POINT/users/by-id/$MOCK_UID/yaml"
    [ "$status" -ne 0 ]
    [[ "$output" =~ "Read-only file system" ]] || [ "$status" -eq 1 ]
}
