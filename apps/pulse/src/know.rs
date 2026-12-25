//! What programs are, in plain words, and which of them belong together.

/// Whether ending something is a good idea.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Safe {
    /// comes back by itself or nobody misses it
    Yes,
    /// closes a program; unsaved work goes with it
    Work,
    /// part of Windows; something will stop working until it is back
    Care,
    /// the PC would stop at once
    Never,
}
impl Safe {
    pub fn text(self) -> &'static str {
        match self {
            Safe::Yes => "Safe to end",
            Safe::Work => "Unsaved work would be lost",
            Safe::Care => "Windows uses it",
            Safe::Never => "Windows cannot run without it",
        }
    }
}

/// file name without .exe, plain name (empty: keep its own), what it does, whether it can go
const KNOWN: &[(&str, &str, &str, Safe)] = &[
    ("system idle process", "Idle", "The part of the processor nobody is using", Safe::Never),
    ("system", "Windows kernel", "The heart of Windows, and its drivers", Safe::Never),
    ("secure system", "Secure kernel", "Keeps passwords and keys apart from everything else", Safe::Never),
    ("registry", "Registry", "Holds the settings of Windows in memory", Safe::Never),
    ("memory compression", "Compressed memory", "Squeezes memory that is rarely used so more fits", Safe::Never),
    ("smss", "Session manager", "Starts Windows and signs people in", Safe::Never),
    ("csrss", "Client server runtime", "Runs windows and threads", Safe::Never),
    ("wininit", "Windows start", "Starts the services of Windows", Safe::Never),
    ("winlogon", "Sign-in", "Signs you in and locks the PC", Safe::Never),
    ("services", "Service controller", "Starts and stops services", Safe::Never),
    ("lsass", "Local security", "Checks passwords and permissions", Safe::Never),
    ("lsaiso", "Isolated security", "Keeps sign-in secrets apart", Safe::Never),
    ("svchost", "Windows services", "Hosts services of Windows", Safe::Care),
    ("dwm", "Desktop window manager", "Draws every window on the screen", Safe::Care),
    ("explorer", "Windows Explorer", "The taskbar, the desktop and folders", Safe::Care),
    ("fontdrvhost", "Font driver", "Draws fonts safely", Safe::Care),
    ("sihost", "Shell infrastructure", "Start menu, notifications and backgrounds", Safe::Care),
    ("taskhostw", "Task host", "Runs scheduled jobs of Windows", Safe::Care),
    ("ctfmon", "Text input", "Keyboards, languages and handwriting", Safe::Care),
    ("textinputhost", "Emoji and touch keyboard", "The panel for emoji, clipboard and touch typing", Safe::Yes),
    ("runtimebroker", "Runtime broker", "Asks permission for store apps", Safe::Yes),
    ("searchhost", "Windows search", "The search box in the Start menu", Safe::Yes),
    ("searchindexer", "Search index", "Lists your files so searching is quick", Safe::Yes),
    ("searchprotocolhost", "Search index helper", "Reads files for the search index", Safe::Yes),
    ("searchfilterhost", "Search index helper", "Reads files for the search index", Safe::Yes),
    ("startmenuexperiencehost", "Start menu", "The Start menu itself", Safe::Yes),
    ("shellexperiencehost", "Windows shell", "Calendar, network and sound flyouts", Safe::Yes),
    ("shellhost", "Quick settings", "Flyouts of the taskbar", Safe::Yes),
    ("widgets", "Widgets", "News and weather in the taskbar", Safe::Yes),
    ("widgetservice", "Widgets", "News and weather in the taskbar", Safe::Yes),
    ("lockapp", "Lock screen", "The picture and clock before you sign in", Safe::Yes),
    ("applicationframehost", "Store app frame", "Holds the windows of store apps", Safe::Yes),
    ("systemsettings", "Settings", "Windows settings", Safe::Yes),
    ("securityhealthsystray", "Windows Security icon", "The shield in the taskbar", Safe::Yes),
    ("securityhealthservice", "Windows Security", "Watches over the security of the PC", Safe::Care),
    ("msmpeng", "Microsoft Defender", "Looks for viruses. Busy while it scans", Safe::Care),
    ("mpdefendercoreservice", "Microsoft Defender", "Looks for viruses", Safe::Care),
    ("nissrv", "Defender network protection", "Looks for attacks from the network", Safe::Care),
    ("wudfhost", "Driver host", "Runs drivers of devices", Safe::Care),
    ("audiodg", "Audio engine", "Mixes and improves sound", Safe::Yes),
    ("spoolsv", "Printing", "Sends pages to the printer", Safe::Yes),
    ("dllhost", "Component host", "Runs parts of other programs", Safe::Yes),
    ("conhost", "Console window", "The window of a command line program", Safe::Yes),
    ("openconsole", "Console window", "The window of a command line program", Safe::Yes),
    ("windowsterminal", "Terminal", "", Safe::Work),
    ("rundll32", "Library runner", "Runs a small part of a program", Safe::Yes),
    ("wmiprvse", "Management provider", "Answers questions about the PC for other programs", Safe::Yes),
    ("wmiapsrv", "Performance adapter", "Gives out performance figures", Safe::Yes),
    ("smartscreen", "SmartScreen", "Checks downloads before they start", Safe::Yes),
    ("aggregatorhost", "Aggregator host", "Collects diagnostics for Windows", Safe::Yes),
    ("trustedinstaller", "Windows installer", "Installs updates of Windows", Safe::Care),
    ("tiworker", "Windows update worker", "Installs updates of Windows", Safe::Care),
    ("mousocoreworker", "Windows update", "Looks for updates", Safe::Yes),
    ("usocoreworker", "Windows update", "Looks for updates", Safe::Yes),
    ("msiexec", "Installer", "Installs or removes a program", Safe::Care),
    ("wlanext", "Wi-Fi", "Runs the wireless driver", Safe::Care),
    ("dashost", "Device pairing", "Finds devices nearby", Safe::Yes),
    ("compactoverlay", "Compact overlay", "", Safe::Yes),
    ("phoneexperiencehost", "Phone Link", "Joins your phone to the PC", Safe::Yes),
    ("crossdeviceservice", "Phone Link", "Joins your phone to the PC", Safe::Yes),
    ("gamebar", "Game Bar", "The Win G overlay", Safe::Yes),
    ("gamebarftserver", "Game Bar", "The Win G overlay", Safe::Yes),
    ("gamebarpresencewriter", "Game Bar", "The Win G overlay", Safe::Yes),
    ("onedrive", "OneDrive", "Keeps your files in the cloud", Safe::Yes),
    ("msedgewebview2", "Edge WebView", "Shows web pages inside other programs", Safe::Work),
    ("msedge", "Microsoft Edge", "Web browser", Safe::Work),
    ("chrome", "Google Chrome", "Web browser. Each tab is its own process", Safe::Work),
    ("firefox", "Firefox", "Web browser", Safe::Work),
    ("brave", "Brave", "Web browser", Safe::Work),
    ("opera", "Opera", "Web browser", Safe::Work),
    ("discord", "Discord", "Chat and calls", Safe::Work),
    ("slack", "Slack", "Chat", Safe::Work),
    ("spotify", "Spotify", "Music", Safe::Work),
    ("steam", "Steam", "Game store and library", Safe::Work),
    ("steamwebhelper", "Steam", "The pages inside Steam", Safe::Work),
    ("epicgameslauncher", "Epic Games", "Game store and library", Safe::Work),
    ("riotclientservices", "Riot Client", "Starts Riot games", Safe::Work),
    ("vgtray", "Riot Vanguard", "Anti-cheat of Riot games", Safe::Care),
    ("vgc", "Riot Vanguard", "Anti-cheat of Riot games", Safe::Care),
    ("nvcontainer", "NVIDIA container", "Services of the graphics driver", Safe::Yes),
    ("nvdisplay.container", "NVIDIA display", "Settings of the graphics driver", Safe::Care),
    ("nvidia overlay", "NVIDIA overlay", "Recording and overlay in games", Safe::Yes),
    ("rtkauduservice64", "Realtek audio", "Settings of the sound card", Safe::Yes),
    ("lghub", "Logitech G HUB", "Mice, keyboards and their lights", Safe::Yes),
    ("lghub_agent", "Logitech G HUB", "Mice, keyboards and their lights", Safe::Yes),
    ("code", "Visual Studio Code", "Code editor", Safe::Work),
    ("node", "Node.js", "Runs JavaScript programs", Safe::Work),
    ("python", "Python", "Runs Python programs", Safe::Work),
    ("pythonw", "Python", "Runs Python programs", Safe::Work),
    ("git", "Git", "Keeps versions of code", Safe::Work),
    ("cargo", "Cargo", "Builds Rust programs", Safe::Work),
    ("rustc", "Rust compiler", "Builds Rust programs", Safe::Work),
    ("rust-analyzer", "Rust analyzer", "Reads Rust code for an editor", Safe::Yes),
    ("powershell", "PowerShell", "Command line", Safe::Work),
    ("pwsh", "PowerShell", "Command line", Safe::Work),
    ("cmd", "Command prompt", "Command line", Safe::Work),
    ("wsl", "Linux", "Linux inside Windows", Safe::Work),
    ("vmmem", "Virtual machine", "Memory of a virtual machine or of Linux", Safe::Work),
    ("vmmemwsl", "Linux", "Memory of Linux inside Windows", Safe::Work),
    ("vmcompute", "Virtual machines", "Starts virtual machines", Safe::Care),
    ("taskmgr", "Task Manager", "The task manager of Windows", Safe::Yes),
    ("rainmeter", "Rainmeter", "Widgets on the desktop", Safe::Yes),
    ("parsecd", "Parsec", "Remote desktop", Safe::Work),
    ("cut", "Cut", "Snips and pictures", Safe::Yes),
    ("stow", "Stow", "Files and folders", Safe::Yes),
    ("reel", "Reel", "Films and music", Safe::Yes),
    ("pulse", "Pulse", "This task manager", Safe::Yes),
];

pub fn stem(name: &str) -> String {
    let l = name.to_lowercase();
    l.strip_suffix(".exe").unwrap_or(&l).to_string()
}
pub fn known(name: &str) -> Option<(&'static str, &'static str, Safe)> {
    let s = stem(name);
    KNOWN.iter().find(|k| k.0 == s).map(|k| (k.1, k.2, k.3))
}
/// Whether it may be ended at all. The name alone is not enough: anybody can call a file lsass.exe.
pub fn safe(name: &str, path: &str) -> Safe {
    let win = in_windows(path) || path.is_empty();
    match known(name) {
        Some((_, _, s @ (Safe::Never | Safe::Care))) if !win && s == Safe::Never => Safe::Work,
        Some((_, _, s)) => s,
        None if in_windows(path) => Safe::Care,
        None => Safe::Work,
    }
}
pub fn in_windows(path: &str) -> bool {
    let p = path.to_lowercase();
    p.get(1..).is_some_and(|p| p.starts_with(":\\windows\\"))
}
fn dir(path: &str) -> &str {
    path.rfind('\\').map_or("", |i| &path[..i])
}
/// Two files of one program: the same folder, or one inside the other's. Folders that hold many programs do not count.
pub fn same_home(a: &str, b: &str) -> bool {
    let (a, b) = (dir(a).to_lowercase(), dir(b).to_lowercase());
    if a.is_empty() || b.is_empty() || in_windows(&format!("{a}\\")) || in_windows(&format!("{b}\\")) {
        return false;
    }
    let (short, long) = if a.len() < b.len() { (&a, &b) } else { (&b, &a) };
    let shared = ["program files", "program files (x86)", "programs", "local", "roaming", "appdata", "bin", "scripts", "downloads", "desktop"];
    if shared.contains(&short.rsplit('\\').next().unwrap_or("")) || short.matches('\\').count() < 2 {
        return a == b && !short.ends_with("\\bin");
    }
    long == short || long.starts_with(&format!("{short}\\"))
}
/// Helpers that are never a program of their own when another program started them.
pub fn helper(name: &str) -> bool {
    let s = stem(name);
    ["conhost", "openconsole", "msedgewebview2", "crashpad_handler", "crashhandler", "crashhandler64", "steamerrorreporter"].contains(&s.as_str()) || s.contains("crashpad")
}

pub fn bytes(n: u64) -> String {
    let (k, m, g) = (1024.0, 1_048_576.0, 1_073_741_824.0);
    let f = n as f64;
    if f >= 1000.0 * g {
        format!("{:.2} TB", f / g / 1024.0)
    } else if f >= g {
        format!("{:.1} GB", f / g)
    } else if f >= 100.0 * m {
        format!("{:.0} MB", f / m)
    } else if f >= m {
        format!("{:.1} MB", f / m)
    } else if n == 0 {
        "0 MB".into()
    } else {
        format!("{:.0} KB", (f / k).max(1.0))
    }
}
pub fn rate(n: f64) -> String {
    if n < 1024.0 { "0 KB/s".into() } else { format!("{}/s", bytes(n as u64)) }
}
/// Networks are sold in bits.
pub fn bits(n: f64) -> String {
    let b = n * 8.0;
    if b >= 1e9 {
        format!("{:.2} Gbps", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} Mbps", b / 1e6)
    } else {
        format!("{:.0} Kbps", b / 1e3)
    }
}
pub fn percent(v: f32) -> String {
    if v < 0.05 {
        "0%".into()
    } else if v < 9.95 {
        format!("{v:.1}%")
    } else {
        format!("{v:.0}%")
    }
}
pub fn span(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{secs} s")
    }
}
pub fn commas(n: u64) -> String {
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn programs_share_a_home() {
        assert!(same_home("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", "C:\\Program Files\\Google\\Chrome\\Application\\120\\x.exe"));
        assert!(!same_home("C:\\Program Files\\a.exe", "C:\\Program Files\\Google\\chrome.exe"));
        assert!(!same_home("C:\\Windows\\System32\\a.exe", "C:\\Windows\\System32\\b.exe"));
        assert!(!same_home("C:\\Users\\me\\AppData\\Local\\a.exe", "C:\\Users\\me\\AppData\\Local\\B\\b.exe"));
    }
    #[test]
    fn a_false_name_is_not_protected() {
        assert_eq!(safe("lsass.exe", "C:\\Windows\\System32\\lsass.exe"), Safe::Never);
        assert_eq!(safe("lsass.exe", "C:\\Users\\me\\Downloads\\lsass.exe"), Safe::Work);
        assert_eq!(safe("lsass.exe", ""), Safe::Never);
    }
    #[test]
    fn numbers_read_well() {
        assert_eq!(bytes(0), "0 MB");
        assert_eq!(bytes(5_452_595), "5.2 MB");
        assert_eq!(bytes(3 << 30), "3.0 GB");
        assert_eq!(percent(0.0), "0%");
        assert_eq!(percent(12.3), "12%");
        assert_eq!(span(90_061), "1 d 1 h");
        assert_eq!(commas(1234567), "1,234,567");
        assert_eq!(bits(1_250_000.0), "10.0 Mbps");
    }
}
