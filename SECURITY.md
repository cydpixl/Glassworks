# Security

Please report a weakness privately: **Security** tab, then **Report a vulnerability**. Not in a public issue.

Worth knowing before you look:

- Cut, and Pulse when it stands in for Task Manager, start as administrator from a scheduled task. They live in
  Program Files for that reason, and must never run anything from a folder that ordinary programs can write to.
- Cut's picture viewer is a separate process without those rights, because pictures come from anywhere.
- Glint listens on UDP port 47811, for the local network only (a firewall rule for this one program). It answers only those
  who sign with the secret from its code. `glintcam.dll` runs inside Windows' camera service, takes no input from the
  network and only copies pictures out of shared memory.
- Pulse sets `Debugger` for `taskmgr.exe` under *Image File Execution Options* when it replaces Task Manager. The switch
  in its settings, and uninstalling, take it away.
- The installer unpacks into Program Files, not into a temporary folder, before it runs anything as administrator.

Only the latest release gets fixes.
