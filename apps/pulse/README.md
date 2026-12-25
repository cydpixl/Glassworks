# Pulse

A task manager for Windows 11 that a person can read. It can stand in for Windows' own everywhere.

| Command | What it does |
| --- | --- |
| `pulse [page]` | opens it, in the window that is already there if there is one |
| `pulse --background` | starts hidden and ready; this is what runs with Windows |
| `pulse --mini` | the small view that stays on top |
| `pulse --install` | for this user, no administrator needed |
| `pulse --install-full` | into Program Files, with administrator rights, in Task Manager's place |
| `pulse --uninstall` | Windows' Task Manager comes back |

## Pages

- **Home**: how the PC is doing, the last hour, who uses the most, and the apps you watch.
- **Apps**, **Performance**, **History**, **Startup**, **Services**, **Users**, **Details**: what Task Manager has.
- **Clean up**: temporary files, caches, crash reports, and apps that are open but unused.
- **Tools**: who uses a file, restart Explorer or the graphics driver, end what hangs, run something.
- **Connections**: which app talks to which address, and who holds a port.

## What needs administrator rights

Ending other users' processes, services, Windows' own temporary files, network use per app, and standing in for Task
Manager. Without them Pulse asks at that moment.

## Without

A graphics card's power draw shows only if its driver tells. Some games with anti-cheat keep their process closed to
everyone, Task Manager included.
