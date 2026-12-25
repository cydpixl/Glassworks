# Security

Please report a weakness privately: **Security** tab, then **Report a vulnerability**. Not in a public issue.

Worth knowing before you look:

- Cut, and Pulse when it stands in for Task Manager, start as administrator from a scheduled task. They live in
  Program Files for that reason, and must never run anything from a folder that ordinary programs can write to.
- Cut's picture viewer is a separate process without those rights, because pictures come from anywhere.
- Pulse sets `Debugger` for `taskmgr.exe` under *Image File Execution Options* when it replaces Task Manager. The switch
  in its settings, and uninstalling, take it away.
- The installer unpacks into Program Files, not into a temporary folder, before it runs anything as administrator.

Only the latest release gets fixes.
