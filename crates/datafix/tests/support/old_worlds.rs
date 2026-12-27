use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use calcite_nbt::{Accounter, Compound, Tag, read_named};

use super::scenes;

const PROPERTIES: &str = "online-mode=false\nlevel-seed=20261106\nserver-port=0\nspawn-protection=0\nmax-tick-time=-1\nspawn-monsters=true\nsync-chunk-writes=true\n";
const STARTUP: Duration = Duration::from_secs(600);
const FORCED: &str = "to be force loaded";
const NOT_FORCED: [&str; 2] = ["Too many chunks", "No chunks were marked"];
const LOADED: &str = "Test passed";
const NOT_LOADED: [&str; 2] = ["Test failed", "is not loaded"];
const RETRY: Duration = Duration::from_millis(250);
const LOADING: Duration = Duration::from_secs(120);

static GENERATING: Mutex<()> = Mutex::new(());

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|dir| dir.join("vanilla.toml").is_file())
        .expect("vanilla.toml above the crate")
        .to_path_buf()
}

pub fn world(version: &str) -> PathBuf {
    let dir = repository().join(".vanilla/old").join(version);
    generate(version, &dir, "", |server, spawn| {
        for command in scenes::commands(version, spawn) {
            server.send(&command);
        }
    })
}

#[allow(dead_code)]
pub fn sites_world() -> PathBuf {
    let dir = repository().join(".vanilla/old").join(scenes::SITES_VERSION).join("sites");
    let mut recipe = PROPERTIES.to_owned();
    for (x, z) in scenes::SITES {
        recipe.push_str(&format!("generate {x} {z} {}\n", scenes::SITE_RADIUS));
    }
    generate(scenes::SITES_VERSION, &dir, &recipe, |server, _| {
        for (x, z) in scenes::SITES {
            server.generate(x, z, scenes::SITE_RADIUS);
        }
    })
}

fn generate(version: &str, dir: &Path, recipe: &str, scene: impl FnOnce(&mut Server, (i32, i32, i32))) -> PathBuf {
    let _guard = GENERATING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let run = dir.join("run");
    if fs::read_to_string(dir.join("world.done")).is_ok_and(|done| done == recipe) {
        return run.join("world");
    }
    let (java, jar) = prepare(version);
    if run.exists() {
        fs::remove_dir_all(&run).expect("clear the old run");
    }
    fs::create_dir_all(&run).expect("create the run folder");
    fs::write(run.join("eula.txt"), "eula=true\n").expect("write eula.txt");
    fs::write(run.join("server.properties"), PROPERTIES).expect("write server.properties");
    let server = Server::start(&java, &jar, &run);
    server.stop();
    let spawn = spawn(&run.join("world/level.dat"));
    let mut server = Server::start(&java, &jar, &run);
    scene(&mut server, spawn);
    server.send("save-all");
    server.wait_for(|line| line.contains("Saved the game") || line.contains("Saved the world"));
    server.stop();
    fs::write(dir.join("world.done"), recipe).expect("mark the world done");
    run.join("world")
}

fn prepare(version: &str) -> (PathBuf, PathBuf) {
    let output = Command::new("bash")
        .arg(repository().join("tools/old-vanilla.sh"))
        .arg(version)
        .stderr(Stdio::inherit())
        .output()
        .expect("run tools/old-vanilla.sh");
    assert!(output.status.success(), "tools/old-vanilla.sh {version} failed");
    let text = String::from_utf8(output.stdout).expect("paths are UTF-8");
    let mut lines = text.lines().rev();
    let jar = PathBuf::from(lines.next().expect("server jar path"));
    let java = PathBuf::from(lines.next().expect("java path"));
    (java, jar)
}

fn spawn(level: &Path) -> (i32, i32, i32) {
    let bytes = fs::read(level).expect("read level.dat");
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(bytes.as_slice()), &mut raw).expect("gunzip level.dat");
    let root = read_named(&raw, &mut Accounter::unlimited()).expect("parse level.dat");
    let data = root.compound("Data").expect("level.dat Data");
    match data.compound("spawn").and_then(|spawn| spawn.int_array("pos")) {
        Some([x, y, z]) => (*x, *y, *z),
        _ => (int(data, "SpawnX"), int(data, "SpawnY"), int(data, "SpawnZ")),
    }
}

fn int(data: &Compound, key: &str) -> i32 {
    data.get(key).and_then(Tag::int_value).unwrap_or(0)
}

struct Server {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

impl Server {
    fn start(java: &Path, jar: &Path, run: &Path) -> Server {
        let mut child = Command::new(java)
            .args(["-Xmx1G", "-jar"])
            .arg(jar)
            .arg("nogui")
            .current_dir(run)
            // Cargo's list of library folders ends up in macOS's message for a library it can't open, and 1.19.4's JNA
            // aborts when that message is long.
            .env_remove("DYLD_FALLBACK_LIBRARY_PATH")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the old server");
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let (sender, lines) = mpsc::channel();
        let log = run.join("console.log");
        std::thread::spawn(move || {
            let mut file = fs::OpenOptions::new().create(true).append(true).open(log).expect("open console.log");
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = writeln!(file, "{line}");
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = Server { child, stdin, lines };
        server.wait_for(|line| line.contains("Done ("));
        server
    }

    fn send(&mut self, command: &str) {
        writeln!(self.stdin, "{command}").expect("write a console command");
        self.stdin.flush().expect("flush the console");
    }

    fn generate(&mut self, x: i32, z: i32, radius: i32) {
        for chunk_x in x - radius..=x + radius {
            let row = format!("{} {} {} {}", chunk_x * 16, (z - radius) * 16, chunk_x * 16, (z + radius) * 16);
            let forced = self.ask(&format!("forceload add {row}"), FORCED, &NOT_FORCED);
            assert!(forced, "the old server refused forceload add {row}");
            let start = Instant::now();
            for chunk_z in z - radius..=z + radius {
                let probe = format!("execute if block {} 0 {} minecraft:bedrock", chunk_x * 16, chunk_z * 16);
                while !self.ask(&probe, LOADED, &NOT_LOADED) {
                    assert!(start.elapsed() < LOADING, "the old server never loaded chunk {chunk_x},{chunk_z}");
                    std::thread::sleep(RETRY);
                }
            }
            self.send(&format!("forceload remove {row}"));
        }
    }

    fn ask(&mut self, command: &str, yes: &str, no: &[&str]) -> bool {
        self.send(command);
        let mut agreed = false;
        self.wait_for(|line| {
            agreed = line.contains(yes);
            agreed || no.iter().any(|answer| line.contains(answer))
        });
        agreed
    }

    fn wait_for(&mut self, mut done: impl FnMut(&str) -> bool) {
        let start = Instant::now();
        while start.elapsed() < STARTUP {
            match self.lines.recv_timeout(Duration::from_secs(1)) {
                Ok(line) if done(&line) => return,
                Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => panic!("the old server exited early"),
            }
        }
        let _ = self.child.kill();
        panic!("the old server timed out");
    }

    fn stop(mut self) {
        self.send("stop");
        let status = self.child.wait().expect("wait for the old server");
        assert!(status.success(), "the old server stopped with {status}");
    }
}
