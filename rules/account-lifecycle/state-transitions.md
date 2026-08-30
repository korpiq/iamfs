# Rule: Account Lifecycle State Transitions

**When to apply:** When implementing any FUSE callback that creates, modifies, or removes user or group entries under `by-id/`.

## States

- **Stub** — directory exists, name file not yet written
- **Active** — fully provisioned in the backing system
- **StaleMarker** — account deleted from backing system; ID dir and id-file preserved as in-memory markers
- **Purged** — removed entirely from VFS

## Transitions

| Trigger | From | To | Backend action |
|---|---|---|---|
| `mkdir by-id/<id>` | — | Stub | none |
| `write username` / `write name` | Stub | Active | `useradd` / `groupadd` |
| `write username` fails | Stub | Stub | revert; no change |
| `rm username` / `rm name` | Active | StaleMarker | `userdel` / `groupdel`; tears down all property nodes and `by-name/` symlink |
| `rmdir by-id/<id>` or `rm by-id/<id>/uid` | StaleMarker | Purged | purge from memory |
| `rmdir by-id/<id>` | Stub | Purged | purge from memory |
| `rmdir by-id/<id>` | Active | — | return `EPERM` (must delete via rm username first) |

## Field-level operations (do not change account state)

- `rm <field>` (e.g. `rm shell`) — empties the backing field via `usermod`; the file node remains visible but empty.
- `rmdir gecos/` — atomically clears all GECOS fields; the `gecos/` directory stays in the VFS.

Source: `docs/iamfs-abstract.md` §4–5 and `docs/iamfs-fuse-rust-design.md` §4.2.