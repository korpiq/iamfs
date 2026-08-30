# Rule: Secure Process Spawning

**When to apply:** Whenever the FUSE daemon needs to execute a host utility (useradd, userdel, usermod, groupadd, groupdel, gpasswd).

Always use `std::process::Command` with explicit `.args()`. Never use `std::process::Command` with shell interpolation, `std::process::Command::new("sh")`, or libc `system()`. Arguments passed via `.args()` are forwarded directly to `execve` — shell metacharacters (`&&`, `|`, `;`) cannot be injected.

Always call `.env_clear()` on the Command before spawning to prevent environment variable hijacking.

```rust
Command::new(&config.backend.useradd)
    .args(["-u", &uid_str, "-s", "/bin/bash", "-m", username])
    .env_clear()
    .status()
```

Exit codes must be translated to POSIX errors using the mapping table in `docs/iamfs-fuse-rust-design.md` §6.2.