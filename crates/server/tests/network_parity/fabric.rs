//! A Fabric server as the reference, for groups that check a ported mod on a modpack build (`CALCITE_MODPACK`): the
//! modpack's own Fabric server, which `tools/modpack-extract.sh` set up with the mods, stands in for vanilla. Both sides
//! then speak Fabric's configuration handshake, and the client compares the configuration packets too, which vanilla
//! groups leave alone.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use super::{MANIFEST_DIR, copper_rails};

/// Groups that run against the modpack's Fabric server.
pub const GROUPS: &[&str] = &[copper_rails::GROUP];
/// What the Fabric server needs from its folder, linked from the modpack's.
const LINKED: [&str; 6] = ["fabric-server-launch.jar", "server.jar", "libraries", "versions", ".fabric", "mods"];
const HEAP: &str = "-Xmx2G";
const CONFIGURATION_LOG: &str = "PARITY_CONFIGURATION_LOG";
pub const MODS_VARIABLE: &str = "CALCITE_MODS";

static SERVERS: Mutex<Vec<SocketAddr>> = Mutex::new(Vec::new());

/// Whether this build can run the group: a Fabric group needs a modpack build with the mod's content.
pub fn runnable(group: &str) -> bool {
    if group == copper_rails::GROUP {
        return calcite_data::Block::from_name("copper_rails:copper_rail").is_some();
    }
    true
}

/// The ported mods our server loads for a Fabric group (`CALCITE_MODS`): those the Fabric server runs, out of every mod
/// the build has.
pub fn mods(group: &str) -> Option<&'static str> {
    (group == copper_rails::GROUP).then_some("copper_rails")
}

/// The modpack's Fabric server folder, when the group runs against Fabric.
pub fn reference(group: &str) -> Option<PathBuf> {
    if !GROUPS.contains(&group) {
        return None;
    }
    let modpack = calcite_vanilla::modpack_dir().expect("a Fabric group runs on a modpack build, with CALCITE_MODPACK set");
    Some(modpack.join("server"))
}

/// Starts the modpack's Fabric server in `dir`, which holds the world and settings as for vanilla.
pub fn server(server: &Path, dir: &Path, jvm_args: &[String]) -> Command {
    for name in LINKED {
        let target = server.join(name);
        assert!(target.exists(), "the modpack's Fabric server has no {}: run tools/modpack-extract.sh", target.display());
        std::os::unix::fs::symlink(&target, dir.join(name)).unwrap_or_else(|error| panic!("cannot link {}: {error}", target.display()));
    }
    let java = calcite_vanilla::Vanilla::locate(Path::new(MANIFEST_DIR)).java();
    let mut command = Command::new(java);
    command.arg(HEAP).args(jvm_args).args(["-jar", "fabric-server-launch.jar", "nogui"]).current_dir(dir);
    command
}

/// Marks both servers of a Fabric group, so the client records their configuration packets.
pub fn mark(addresses: [SocketAddr; 2]) {
    SERVERS.lock().expect("no Fabric server lookup panicked").extend(addresses);
}

/// With `PARITY_CONFIGURATION_LOG` naming a folder, writes each configuration packet in full, one hex line per packet,
/// to `<folder>/<port>.txt`, since failures show long packets cut short.
pub fn log_configuration(address: SocketAddr, packet: &[u8]) {
    let Some(folder) = std::env::var_os(CONFIGURATION_LOG) else {
        return;
    };
    let line: String = packet.iter().map(|byte| format!("{byte:02x}")).collect();
    let file = Path::new(&folder).join(format!("{}.txt", address.port()));
    let mut text = std::fs::read_to_string(&file).unwrap_or_default();
    text.push_str(&line);
    text.push('\n');
    std::fs::write(&file, text).unwrap_or_else(|error| panic!("cannot write {}: {error}", file.display()));
}

pub fn marked(address: SocketAddr) -> bool {
    SERVERS.lock().expect("no Fabric server lookup panicked").contains(&address)
}
