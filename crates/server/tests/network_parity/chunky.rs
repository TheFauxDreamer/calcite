//! Chunky against the modpack's Fabric server (see `fabric.rs`): every `/chunky` command's answers, and a task that
//! generates a small square, whose chunks the world comparison then checks.
//!
//! A command block starts the task, so it has no owner who would hear when it finished: that message, like the
//! progress lines on the console, says how long it took.
//!
//! `/chunky debug map` then draws the saved world, one chunk a pixel, and the empty Nether, whose width shares pixels
//! between chunks. The two servers' images are compared by what they show.

use std::io::Read;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use calcite_protocol::play;

use super::boats::run;
use super::join::Session;
use super::passive_shield;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "chunky";
pub const PROPERTIES: &str = "enable-command-block=true\n";
/// The settings file, written at startup.
pub const CONFIG: &str = "config/chunky/config.json";
/// The Operator at level 4 here, so `/save-all flush` (an owner's command) writes the generated chunks before the maps
/// are drawn from the region files.
pub const FILES: &[(&str, &str)] = &[("ops.json", "[{\"uuid\": \"c56edac6-1134-3a46-a76a-95dc980838f5\", \"name\": \"Operator\", \"level\": 4, \"bypassesPlayerLimit\": false}]")];
/// Console lines whose numbers depend on how fast chunks generate.
pub const TIMING_DEPENDENT: [&str; 2] = ["[Chunky] Task running for ", "[Chunky] Task finished for "];

const QUIET: Duration = Duration::from_millis(600);
/// Long enough for the square to generate on both servers.
const GENERATION: Duration = Duration::from_secs(8);
/// How long a generation map may take to draw, from the command and between its messages.
const MAPPING: Duration = Duration::from_secs(3);
/// Someone without operator permissions.
const PLAIN: &str = "Plain";
/// The images `/chunky debug map` writes.
pub const MAPS: [&str; 2] = ["config/chunky/debug/minecraft/overworld.png", "config/chunky/debug/minecraft/the_nether.png"];

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), GROUP, &[(OPERATOR, commands), (OPERATOR, generates), (PLAIN, refused)])
}

fn commands(session: &mut Session) {
    for command in [
        "chunky",
        "chunky help 2",
        "chunky help 9",
        "chunky nonsense",
        "chunky selection",
        "chunky world the_nether",
        // Not `chunky world nowhere`: it lists the worlds in an order that changes with the mods the Fabric server has.
        "chunky world",
        "chunky center 100 -50",
        "chunky center 1k",
        "chunky center",
        "chunky radius 64",
        "chunky radius +16 2c",
        "chunky radius -100",
        "chunky shape circle",
        "chunky radius 20 30",
        "chunky shape blob",
        "chunky shape TRIANGLE",
        "chunky pattern spiral",
        "chunky pattern csv",
        "chunky pattern csv chunks",
        "chunky pattern zigzag",
        "chunky corners 0 0 32 64",
        "chunky corners 0 0 32",
        "chunky spawn",
        "chunky worldborder",
        "chunky worldborder minecraft:the_end",
        "chunky selection",
        "chunky silent",
        "chunky silent",
        "chunky quiet 5",
        "chunky quiet x",
        "chunky limit 0",
        "chunky limit 20",
        "chunky progress",
        "chunky pause",
        "chunky pause minecraft:overworld",
        "chunky cancel",
        "chunky confirm",
        "chunky continue",
        "chunky debug",
        "chunky debug errors",
        "chunky debug errors",
        "chunky reload",
        "chunky reload tasks",
        "chunky trim minecraft:overworld square 0 0 2000 2000 outside inhabited=5m unmodified=2d",
        "chunky trim minecraft:overworld circle 0 0 100 100 sideways",
        "chunky trim minecraft:overworld circle 0 0 100 100 inside bogus=1",
        "chunky start minecraft:overworld square 0 0 99999999",
        "chunky pattern ring",
    ] {
        run(session, command);
    }
    session.step("waits", &[], QUIET);
}

fn generates(session: &mut Session) {
    // Silent mode keeps the progress boss bar hidden: its updates follow wall time.
    run(session, "chunky silent");
    // No random ticks while the block stands on the grass, which one could turn to dirt on one server only.
    run(session, "gamerule random_tick_speed 0");
    run(session, "setblock 4 -60 4 minecraft:command_block{Command:\"chunky start minecraft:overworld square 0 0 40\"}");
    run(session, "setblock 4 -60 5 minecraft:redstone_block");
    // The block saves when and what it last ran, which differs between the servers: it goes once it has run.
    run(session, "fill 4 -60 4 4 -60 5 minecraft:air");
    run(session, "gamerule random_tick_speed 3");
    session.step("waits for the square", &[], GENERATION);
    run(session, "save-all flush");
    run(session, "chunky radius 400");
    map(session);
    run(session, "chunky world minecraft:the_nether");
    run(session, "chunky radius 33000");
    map(session);
    run(session, "chunky progress");
    run(session, "chunky continue");
    run(session, "chunky cancel minecraft:overworld");
    // The trim the first scenario left pending runs, but its sender was the player's earlier session: no answer.
    run(session, "chunky confirm");
}

/// What a player may not run is refused as if it weren't there, and `/help` leaves it out.
fn refused(session: &mut Session) {
    for command in ["chunky", "chunky progress", "chunky nonsense", "chunky radius", "execute run chunky", "help", "help chunky", "help chunky start"] {
        run(session, command);
    }
    // The command of Passive Shield's library, which isn't ported.
    let line: String = format!("/{} ", passive_shield::LIBRARY_COMMAND).bytes().map(|byte| format!("{byte:02x}")).collect();
    session.transcript.packets.retain(|packet| !packet.contains(&line));
}

/// `/chunky debug map`: its answer comes once the image is written.
fn map(session: &mut Session) {
    let command = "chunky debug map";
    session.step(&format!("/{command}"), &[play::chat_command(command)], MAPPING);
}

/// Compares the generation maps both servers drew, pixel by pixel in colour, whatever palette each file holds.
pub fn compare_maps(fabric: &Path, ours: &Path) -> Vec<String> {
    MAPS.iter()
        .filter_map(|file| {
            let (theirs, mine) = (decoded(&fabric.join(file)), decoded(&ours.join(file)));
            match (theirs, mine) {
                (Ok(theirs), Ok(mine)) if theirs == mine => None,
                (Ok((width, height, theirs)), Ok((our_width, our_height, mine))) => {
                    if (width, height) != (our_width, our_height) {
                        return Some(format!("{file}: fabric drew {width}x{height}, ours {our_width}x{our_height}"));
                    }
                    let at = theirs.iter().zip(&mine).position(|(a, b)| a != b).unwrap_or(0);
                    Some(format!("{file}: pixel {}, {} is {:08x} on fabric, {:08x} ours", at as u32 % width, at as u32 / width, theirs[at], mine[at]))
                }
                (theirs, mine) => Some(format!("{file}: fabric {:?}, ours {:?}", theirs.err(), mine.err())),
            }
        })
        .collect()
}

/// A paletted PNG's width, height and pixels as RGBA.
fn decoded(path: &Path) -> Result<(u32, u32, Vec<u32>), String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut at = 8;
    let (mut header, mut palette, mut alpha, mut data) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    while at + 8 <= bytes.len() {
        let length = u32::from_be_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) as usize;
        let body = bytes.get(at + 8..at + 8 + length).ok_or("a chunk runs past the end")?;
        match &bytes[at + 4..at + 8] {
            b"IHDR" => header = body.to_vec(),
            b"PLTE" => palette = body.to_vec(),
            b"tRNS" => alpha = body.to_vec(),
            b"IDAT" => data.extend_from_slice(body),
            _ => {}
        }
        at += 12 + length;
    }
    let [width, height] = [0, 4].map(|start| u32::from_be_bytes(header[start..start + 4].try_into().expect("4 bytes")));
    let (depth, kind, interlace) = (header[8], header[9], header[12]);
    if kind != 3 || interlace != 0 || !matches!(depth, 1 | 2 | 4 | 8) {
        return Err(format!("colour type {kind}, depth {depth}, interlace {interlace}: not a plain paletted image"));
    }
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(&data[..]).read_to_end(&mut raw).map_err(|error| error.to_string())?;
    let row = (width as usize * depth as usize).div_ceil(8);
    let mut previous = vec![0u8; row];
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    for line in raw.chunks(row + 1).take(height as usize) {
        let (filter, line) = (line[0], &line[1..]);
        let mut current = vec![0u8; row];
        for index in 0..row {
            let (left, up) = (if index > 0 { current[index - 1] } else { 0 }, previous[index]);
            let corner = if index > 0 { previous[index - 1] } else { 0 };
            current[index] = line[index].wrapping_add(match filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => paeth(left, up, corner),
                other => return Err(format!("filter {other}")),
            });
        }
        for x in 0..width as usize {
            let bit = x * depth as usize;
            let sample = (current[bit / 8] >> (8 - depth as usize - bit % 8)) & ((1u16 << depth) - 1) as u8;
            let index = usize::from(sample);
            let colour = palette.get(index * 3..index * 3 + 3).ok_or(format!("index {index} past the palette"))?;
            let opacity = alpha.get(index).copied().unwrap_or(0xff);
            pixels.push(u32::from_be_bytes([colour[0], colour[1], colour[2], opacity]));
        }
        previous = current;
    }
    Ok((width, height, pixels))
}

fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let estimate = i16::from(left) + i16::from(up) - i16::from(corner);
    let (to_left, to_up, to_corner) = ((estimate - i16::from(left)).abs(), (estimate - i16::from(up)).abs(), (estimate - i16::from(corner)).abs());
    if to_left <= to_up && to_left <= to_corner {
        left
    } else if to_up <= to_corner {
        up
    } else {
        corner
    }
}
