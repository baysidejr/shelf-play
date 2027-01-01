//! Wi-Fi, Bluetooth and sound of our own system. The programs that every Linux system has for them do the
//! work, and the rights are those of whoever sits at the TV.

use std::ffi::OsString;
use std::io::{Error, ErrorKind, Result};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use contracts::{
    AskBluetooth, AskSound, AskWifi, BluetoothDevice, BluetoothView, SoundOutput, SoundView,
    WifiNetwork, WifiView,
};
use serde_json::Value;

const QUICK: Duration = Duration::from_secs(15);
/// A router or a controller can take its time.
const CONNECTING: Duration = Duration::from_secs(60);
/// Bluetooth looks for this long after somebody looked at the page.
const SCAN: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
pub struct Connections {
    /// Stands in front of the name of each program. Only tests have something here.
    pub through: Vec<OsString>,
    scan: Mutex<Option<Instant>>,
}

impl Clone for Connections {
    fn clone(&self) -> Self {
        Self::new(self.through.clone())
    }
}

impl Connections {
    pub fn new(through: Vec<OsString>) -> Self {
        Self {
            through,
            scan: Mutex::new(None),
        }
    }

    fn command(&self, program: &str, arguments: &[&str]) -> Command {
        let mut words = self.through.iter().cloned().chain([program.into()]);
        let mut command = Command::new(words.next().unwrap_or_default());
        // What these say gets read here.
        command.args(words).args(arguments).env("LC_ALL", "C.UTF-8");
        command
    }

    pub fn run(&self, program: &str, arguments: &[&str], limit: Duration) -> Result<String> {
        let output = desktop::output_within(&mut self.command(program, arguments), limit)?;
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        if output.status.success() {
            return Ok(said);
        }
        // bluetoothctl says what went wrong on its usual output. Neither ever names a password.
        let wrong = String::from_utf8_lossy(&output.stderr);
        let why = [last_line(&wrong), last_line(&said)]
            .into_iter()
            .find(|why| !why.is_empty());
        Err(Error::other(why.unwrap_or(program)))
    }

    pub fn wifi(&self) -> Result<WifiView> {
        let devices = self.run("nmcli", &["-t", "-f", "TYPE,STATE", "device"], QUICK)?;
        let is = |kind: &str, state: &str| {
            let mut lines = devices.lines().map(fields);
            lines.any(|line| {
                line[0] == kind && line.get(1).is_some_and(|now| now.starts_with(state))
            })
        };
        let has_wifi = is("wifi", "");
        let mut networks: Vec<WifiNetwork> = Vec::new();
        if has_wifi {
            let known = self.known()?;
            let shown = [
                "-t",
                "-f",
                "IN-USE,SIGNAL,SECURITY,SSID",
                "device",
                "wifi",
                "list",
            ];
            for line in self.run("nmcli", &shown, QUICK)?.lines() {
                let [used, strength, security, name] = &fields(line)[..] else {
                    continue;
                };
                // A hidden one has no name.
                if name.is_empty() {
                    continue;
                }
                let found = WifiNetwork {
                    name: name.clone(),
                    strength: strength.parse().unwrap_or(0),
                    connected: used == "*",
                    known: known.contains(name),
                    needs_password: !security.is_empty() && security != "--",
                };
                // One router can send on several channels.
                match networks.iter_mut().find(|one| one.name == found.name) {
                    Some(old)
                        if (found.connected, found.strength) > (old.connected, old.strength) =>
                    {
                        *old = found;
                    }
                    Some(_) => {}
                    None => networks.push(found),
                }
            }
            networks.sort_by_key(|one| std::cmp::Reverse((one.connected, one.strength)));
        }
        Ok(WifiView {
            wired: is("ethernet", "connected"),
            has_wifi,
            networks,
        })
    }

    fn known(&self) -> Result<Vec<String>> {
        let all = self.run("nmcli", &["-t", "-f", "TYPE,NAME", "connection"], QUICK)?;
        let wireless = all
            .lines()
            .map(fields)
            .filter(|line| line[0].contains("wireless"));
        Ok(wireless.filter_map(|line| line.get(1).cloned()).collect())
    }

    pub fn ask_wifi(&self, wanted: &AskWifi) -> Result<()> {
        match wanted {
            AskWifi::Forget { name } => {
                self.run("nmcli", &["connection", "delete", "id", name], QUICK)?;
            }
            AskWifi::Connect { name, password } => {
                let is_known = self.known()?.contains(name);
                if is_known && password.is_none() {
                    let up = ["--wait", "45", "connection", "up", "id", name];
                    return self.run("nmcli", &up, CONNECTING).map(drop);
                }
                // The router can have a new password.
                if is_known {
                    self.run("nmcli", &["connection", "delete", "id", name], QUICK)?;
                }
                let mut join = vec!["--wait", "45", "device", "wifi", "connect", name];
                if let Some(password) = password {
                    join.extend(["password", password]);
                }
                if let Err(error) = self.run("nmcli", &join, CONNECTING) {
                    // Or it would try the wrong password again and again.
                    let _ = self.run("nmcli", &["connection", "delete", "id", name], QUICK);
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    pub fn bluetooth(&self) -> Result<BluetoothView> {
        let bluetooth = |arguments: &[&str]| self.run("bluetoothctl", arguments, QUICK);
        let has_bluetooth = bluetooth(&["list"]).is_ok_and(|list| list.contains("Controller"));
        let mut devices = Vec::new();
        if has_bluetooth {
            self.look_for_devices();
            let paired = addresses(&bluetooth(&["devices", "Paired"])?);
            let connected = addresses(&bluetooth(&["devices", "Connected"])?);
            for (address, name) in addresses(&bluetooth(&["devices"])?) {
                let is_in = |list: &[(String, String)]| list.iter().any(|(one, _)| *one == address);
                let (paired, connected) = (is_in(&paired), is_in(&connected));
                // What doesn't say its name is a phone or a lamp of the neighbors.
                if name.replace('-', ":") != address || paired {
                    devices.push(BluetoothDevice {
                        address,
                        name,
                        paired,
                        connected,
                    });
                }
            }
            devices
                .sort_by_cached_key(|one| (!one.connected, !one.paired, one.name.to_lowercase()));
        }
        Ok(BluetoothView {
            has_bluetooth,
            devices,
        })
    }

    /// New devices only show up while something looks for them.
    fn look_for_devices(&self) {
        let mut scan = self
            .scan
            .lock()
            .unwrap_or_else(|broken| broken.into_inner());
        if scan.is_some_and(|since| since.elapsed() < SCAN) {
            return;
        }
        *scan = Some(Instant::now());
        let limit = SCAN.as_secs().to_string();
        let mut look = self.command("bluetoothctl", &["--timeout", &limit, "scan", "on"]);
        std::thread::spawn(move || desktop::output_within(&mut look, SCAN + QUICK));
    }

    pub fn ask_bluetooth(&self, wanted: &AskBluetooth) -> Result<()> {
        let (AskBluetooth::Connect { address } | AskBluetooth::Forget { address }) = wanted;
        let is_address = address.len() == 17
            && address
                .chars()
                .all(|letter| letter == ':' || letter.is_ascii_hexdigit());
        if !is_address {
            return Err(ErrorKind::InvalidInput.into());
        }
        if matches!(wanted, AskBluetooth::Forget { .. }) {
            return self
                .run("bluetoothctl", &["remove", address], QUICK)
                .map(drop);
        }
        let paired = addresses(&self.run("bluetoothctl", &["devices", "Paired"], QUICK)?);
        if !paired.iter().any(|(one, _)| one == address) {
            let pair = [
                "--agent",
                "NoInputNoOutput",
                "--timeout",
                "45",
                "pair",
                address,
            ];
            self.run("bluetoothctl", &pair, CONNECTING)?;
        }
        // Then a controller can wake up its connection by itself.
        self.run("bluetoothctl", &["trust", address], QUICK)?;
        self.run(
            "bluetoothctl",
            &["--timeout", "30", "connect", address],
            CONNECTING,
        )?;
        Ok(())
    }

    pub fn sound(&self) -> Result<SoundView> {
        let used = self.run("pactl", &["get-default-sink"], QUICK)?;
        let all = self.run("pactl", &["--format=json", "list", "sinks"], QUICK)?;
        let all: Vec<Value> = serde_json::from_str(last_line(&all))?;
        let outputs = all.iter().filter_map(|one| {
            let id = one["name"].as_str()?;
            let volumes = one["volume"].as_object()?.values();
            let volumes = volumes.filter_map(|side| {
                let text = side["value_percent"].as_str()?;
                text.trim().trim_end_matches('%').parse::<u16>().ok()
            });
            let is_silent = one["mute"].as_bool() == Some(true);
            Some(SoundOutput {
                id: id.into(),
                name: one["description"].as_str().unwrap_or(id).into(),
                in_use: id == last_line(&used),
                volume: volumes.max().filter(|_| !is_silent).unwrap_or(0),
            })
        });
        Ok(SoundView {
            outputs: outputs.collect(),
        })
    }

    pub fn ask_sound(&self, wanted: &AskSound) -> Result<()> {
        if let Some(output) = &wanted.output {
            if !self.sound()?.outputs.iter().any(|one| one.id == *output) {
                return Err(ErrorKind::InvalidInput.into());
            }
            self.run("pactl", &["set-default-sink", output], QUICK)?;
        }
        if let Some(volume) = wanted.volume {
            let volume = format!("{}%", volume.min(100));
            self.run("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "0"], QUICK)?;
            self.run(
                "pactl",
                &["set-sink-volume", "@DEFAULT_SINK@", &volume],
                QUICK,
            )?;
        }
        Ok(())
    }
}

pub fn last_line(text: &str) -> &str {
    text.trim().lines().last().unwrap_or_default()
}

/// The parts of a line of `nmcli -t`, which writes `\:` for a colon. There is always at least one.
fn fields(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut letters = line.chars();
    while let Some(letter) = letters.next() {
        match letter {
            ':' => all.push(String::new()),
            letter => {
                let plain = if letter == '\\' {
                    letters.next()
                } else {
                    Some(letter)
                };
                all.last_mut().unwrap().extend(plain);
            }
        }
    }
    all
}

/// From lines such as `Device AA:BB:CC:DD:EE:FF Xbox Wireless Controller`.
fn addresses(text: &str) -> Vec<(String, String)> {
    let lines = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Device "));
    let pairs = lines.filter_map(|line| line.split_once(' '));
    pairs
        .map(|(address, name)| (address.into(), name.trim().into()))
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const PLAYS: &str = r#"
        echo "$*" >>"$0"
        case "$*" in
            *"TYPE,STATE device") printf 'ethernet:unavailable\nwifi:connected\nloopback:connected (externally)\n';;
            *"TYPE,NAME connection") printf '802-11-wireless:Home\n802-3-ethernet:Wired\n';;
            *"wifi list") printf ' :40:WPA2:Home\n*:72:WPA2:Home\n :90::Caf\\: free\n :20:WPA3:\n';;
            *"connect Wrong"*) echo "Error: Secrets were required, but not provided." >&2; exit 4;;
            "bluetoothctl list") echo "Controller 00:11:22:33:44:55 tv [default]";;
            *"devices Paired") echo "Device 00:00:00:00:00:01 Pad";;
            *"devices Connected") ;;
            *devices) printf 'Device 00:00:00:00:00:02 00-00-00-00-00-02\nDevice 00:00:00:00:00:03 Headphones\n'
                echo "Device 00:00:00:00:00:01 Pad";;
            *get-default-sink) echo tv;;
            *"list sinks") echo '[{"name": "tv", "description": "TV", "mute": false, "volume": {"left": {"value_percent": "40%"}, "right": {"value_percent": "45%"}}}, {"name": "box", "description": "Box", "mute": true, "volume": {"mono": {"value_percent": "9%"}}}]';;
        esac"#;

    #[test]
    fn it_reads_and_changes_connections() {
        let notes = std::env::temp_dir().join(format!("connections-{}", std::process::id()));
        let through = ["sh", "-c", PLAYS, notes.to_str().unwrap()].map(OsString::from);
        let connections = Connections::new(through.into());

        let wifi = connections.wifi().unwrap();
        assert!(!wifi.wired && wifi.has_wifi);
        let names: Vec<_> = wifi.networks.iter().map(|one| &*one.name).collect();
        assert_eq!(names, ["Home", "Caf: free"]);
        let home = &wifi.networks[0];
        assert!(home.connected && home.known && home.needs_password && home.strength == 72);
        assert!(!wifi.networks[1].needs_password);

        let bluetooth = connections.bluetooth().unwrap();
        let names: Vec<_> = bluetooth.devices.iter().map(|one| &*one.name).collect();
        assert_eq!(names, ["Pad", "Headphones"]);

        let sound = connections.sound().unwrap();
        assert!(sound.outputs[0].in_use && sound.outputs[0].volume == 45);
        assert_eq!(sound.outputs[1].volume, 0);

        // The search for devices notes itself whenever it likes.
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(&notes, "").unwrap();
        let join = |name: &str, password: Option<&str>| {
            connections.ask_wifi(&AskWifi::Connect {
                name: name.into(),
                password: password.map(Into::into),
            })
        };
        join("Home", None).unwrap();
        let refused = join("Wrong", Some("secret")).unwrap_err();
        assert!(!refused.to_string().contains("secret"));
        let pad = |number| format!("00:00:00:00:00:0{number}");
        let connect = |address| connections.ask_bluetooth(&AskBluetooth::Connect { address });
        connect(pad(3)).unwrap();
        assert!(connect("--help".into()).is_err());
        let ask = |output: &str| {
            connections.ask_sound(&AskSound {
                output: Some(output.into()),
                volume: Some(300),
            })
        };
        ask("box").unwrap();
        assert!(ask("-x").is_err());
        let noted = std::fs::read_to_string(&notes).unwrap();
        let changes: Vec<_> = noted
            .lines()
            .filter(|line| {
                !line.contains(" -t ") && !line.contains("devices") && !line.contains("list")
            })
            .filter(|line| !line.contains("get-"))
            .collect();
        assert_eq!(
            changes,
            [
                "nmcli --wait 45 connection up id Home",
                "nmcli --wait 45 device wifi connect Wrong password secret",
                "nmcli connection delete id Wrong",
                "bluetoothctl --agent NoInputNoOutput --timeout 45 pair 00:00:00:00:00:03",
                "bluetoothctl trust 00:00:00:00:00:03",
                "bluetoothctl --timeout 30 connect 00:00:00:00:00:03",
                "pactl set-default-sink box",
                "pactl set-sink-mute @DEFAULT_SINK@ 0",
                "pactl set-sink-volume @DEFAULT_SINK@ 100%",
            ]
        );
        let _ = std::fs::remove_file(&notes);
    }
}
