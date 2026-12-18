//! The layout of a World's save file.
//!
//! ```text
//! offset   size  what
//! 0        8     magic: `BNIWORLD`
//! 8        4     the format revision, a little-endian u32: `FORMAT`
//! 12       4     the header's length in bytes, a little-endian u32: n
//! 16       n     the header: a `Header`, as UTF-8 RON
//! 16 + n   m     the body: zlib-compressed; the header gives its length m and its CRC-32
//! ```
//!
//! The header holds what the catalog lists, so a listing reads the first few hundred bytes of
//! each file and never its Cells. The body holds, before compression, in little-endian binary:
//!
//! 1. horizontal Chunk counts (u32), bottom and exclusive top Y (i32), floor protection (u8),
//!    followed by the rules, each as RON text: the Elements the world generator was built with and the
//!    Elements the simulation ran with, both as Elements files, then the simulation settings;
//! 2. the player: feet, velocity, yaw and pitch as f32, then movement mode and grounded as u8;
//! 3. the checkpoint: Element names; focus; the Active Region's placement; Tick count; Mass lost
//!    to space; then each Chunk with its Settled flag and contents. A Chunk's Cells are stored a
//!    field at a time: every Element index, then every Mass, then every temperature's bits,
//!    which compresses far better than Cell by Cell;
//! 4. for Survival, the original spawn Cell (x, y and z as i32), then the player's vitals: health
//!    (u32), body temperature (f32), Ticks until the next breath, Ticks without a breath and the
//!    grams of a held breath (u32 each). Revisions 3 and 4 end after the spawn, and load with a
//!    body as it starts.
//! 5. from revision 6, Survival adds 36 inventory Cells (Vacuum for an empty slot), slots 0–8
//!    being the Hotbar, then the selected Hotbar slot (u8) and the placement Mass in grams
//!    (u32). Revisions 6 and 7 hold nine slot indices, the old key bindings, between the Cells
//!    and the selected slot; they are read and dropped, so every stack loads in its slot.
//!
//! 6. from revision 7, Sandbox ends with health (u32) and body temperature (f32).
//!
//! Text is a u32 byte length followed by UTF-8. Every float is stored by its bits, so it comes
//! back exactly, NaN payloads and −0 included.

use std::io::{self, Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use serde::{Deserialize, Serialize};
use sim::{
    Cell, CellPos, Checkpoint, ChunkCheckpoint, ChunkContents, ChunkPos, ElementTable, SimSettings,
    Vitals,
};

use super::{GameMode, PlayerState, StoreError, WorldSave};
use crate::player::movement::{Body, MoveMode};
use crate::sim_bridge::{Generation, SimCapture};

/// The first bytes of every save file.
const MAGIC: [u8; 8] = *b"BNIWORLD";

/// The revision of this layout. Bump it with any change to the layout, including the header's
/// fields and the body's encoding. Revisions 2 and 3 use the default morning offset, and
/// Survival saves before revision 5 a fresh body.
pub(super) const FORMAT: u32 = 8;

/// The first revision whose Survival saves hold the player's vitals.
const VITALS_FORMAT: u32 = 5;

/// The first revision whose Survival saves have no key bindings: the Hotbar is slots 0–8.
const KEYLESS_HOTBAR_FORMAT: u32 = 8;

/// The magic, the format revision and the header's length.
const PREFIX_LEN: usize = 16;

/// The longest header read. Real ones are a few hundred bytes; this only stops a damaged length
/// from asking for gigabytes.
const MAX_HEADER_LEN: u32 = 64 * 1024;

/// What a save file says about its World before the body: everything the catalog lists, and
/// what's needed to check the body.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Header {
    pub name: String,
    pub seed: u64,
    /// When the World was last played, in milliseconds since the Unix epoch.
    pub last_played_ms: u64,
    pub mode: GameMode,
    #[serde(default)]
    pub daylight: crate::daylight::DaylightClock,
    /// The [`worldgen::RULES_REVISION`] the World's terrain was generated under.
    pub generation_rules: u32,
    /// The [`sim::RULES_REVISION`] the checkpoint was captured under.
    pub simulation_rules: u32,
    /// The body's length in bytes, as stored.
    pub body_len: u64,
    /// The CRC-32 of the body, as stored.
    pub body_crc32: u32,
    /// The revision the file was written in, from its prefix rather than its header text.
    #[serde(skip)]
    pub format: u32,
}

impl Header {
    /// The header of a save of `body` under this build's rules.
    pub fn new(
        name: String,
        seed: u64,
        mode: GameMode,
        daylight: crate::daylight::DaylightClock,
        last_played_ms: u64,
        body: &[u8],
    ) -> Self {
        Self {
            name,
            seed,
            last_played_ms,
            mode,
            daylight,
            generation_rules: worldgen::RULES_REVISION,
            simulation_rules: sim::RULES_REVISION,
            body_len: body.len() as u64,
            body_crc32: crc32fast::hash(body),
            format: FORMAT,
        }
    }
}

/// Damage found while reading a save, in words.
fn corrupt(what: impl Into<String>) -> StoreError {
    StoreError::Corrupt(what.into())
}

/// The whole save file: the prefix, `header` and `body`. The prefix names the header's own
/// revision, so renaming an older save keeps its body readable.
pub(super) fn assemble(header: &Header, body: &[u8]) -> Vec<u8> {
    let text = ron::ser::to_string_pretty(header, ron::ser::PrettyConfig::default())
        .expect("a header can be written as RON");
    let header_len = u32::try_from(text.len()).expect("a header is short");
    let mut file = Vec::with_capacity(PREFIX_LEN + text.len() + body.len());
    file.extend_from_slice(&MAGIC);
    file.extend_from_slice(&header.format.to_le_bytes());
    file.extend_from_slice(&header_len.to_le_bytes());
    file.extend_from_slice(text.as_bytes());
    file.extend_from_slice(body);
    file
}

/// Reads a save file's prefix and header from `file`, which is `file_len` bytes long, and checks
/// that the file's length is what the header says. Reads nothing of the body.
pub(super) fn read_header(file: &mut impl Read, file_len: u64) -> Result<Header, StoreError> {
    let mut prefix = [0; PREFIX_LEN];
    file.read_exact(&mut prefix)
        .map_err(|error| match error.kind() {
            io::ErrorKind::UnexpectedEof => corrupt("the file is too short to be a World save"),
            _ => StoreError::Io(error),
        })?;
    if prefix[..8] != MAGIC {
        return Err(corrupt("the file isn't a World save"));
    }
    let format = u32::from_le_bytes(prefix[8..12].try_into().expect("4 bytes"));
    if !(2..=FORMAT).contains(&format) {
        return Err(StoreError::Incompatible(super::Incompatibility::Format {
            saved: format,
            supported: FORMAT,
        }));
    }
    let header_len = u32::from_le_bytes(prefix[12..16].try_into().expect("4 bytes"));
    if header_len > MAX_HEADER_LEN {
        return Err(corrupt(format!("the header claims {header_len} bytes")));
    }
    let mut text = vec![0; header_len as usize];
    file.read_exact(&mut text)
        .map_err(|error| match error.kind() {
            io::ErrorKind::UnexpectedEof => corrupt("the file ends inside its header"),
            _ => StoreError::Io(error),
        })?;
    let text = std::str::from_utf8(&text).map_err(|_| corrupt("the header isn't text"))?;
    let mut header: Header = ron::from_str(text)
        .map_err(|error| corrupt(format!("the header is unreadable: {error}")))?;
    header.format = format;
    if format == 2 && header.mode != GameMode::Sandbox {
        return Err(corrupt("revision 2 only supports Sandbox"));
    }
    let expected_len = (PREFIX_LEN as u64 + u64::from(header_len)).saturating_add(header.body_len);
    if file_len < expected_len {
        return Err(corrupt(format!(
            "the file is cut short: {file_len} bytes of {expected_len}"
        )));
    }
    if file_len > expected_len {
        return Err(corrupt(format!(
            "the file has {} bytes too many",
            file_len - expected_len
        )));
    }
    Ok(header)
}

/// A whole save file's header and its body, as stored.
pub(super) fn split(bytes: &[u8]) -> Result<(Header, &[u8]), StoreError> {
    let mut reader = bytes;
    let header = read_header(&mut reader, bytes.len() as u64)?;
    // `read_header` checked that exactly the body is left.
    Ok((header, reader))
}

/// The body of a save of `save`, compressed. `save` must hold a [`Generation`].
pub(super) fn encode_body(save: &WorldSave, generation: &Generation) -> Vec<u8> {
    let mut raw = Writer::default();
    let capture = &save.capture;
    raw.generation(generation);
    raw.text(&capture.elements.to_ron());
    raw.text(&ron::to_string(&capture.settings).expect("settings can be written as RON"));
    raw.player(&save.player);
    raw.checkpoint(&capture.checkpoint);
    if let Some(state) = capture.survival {
        raw.i32(state.spawn.x);
        raw.i32(state.spawn.y);
        raw.i32(state.spawn.z);
        raw.vitals(&state.vitals);
        let inventory = state.inventory;
        raw.cells(&inventory.slots.map(|slot| slot.unwrap_or(Cell::VACUUM)));
        raw.u8(inventory.selected);
        raw.u32(inventory.grams);
    } else {
        raw.u32(capture.sandbox_body.health);
        raw.f32(capture.sandbox_body.temperature_k);
    }

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder
        .write_all(&raw.0)
        .and_then(|()| encoder.finish())
        .expect("compressing into memory can't fail")
}

/// The rules a save's body holds, before its player and checkpoint.
pub(super) struct SavedRules {
    pub generator_elements: ElementTable,
    pub elements: ElementTable,
    pub settings: SimSettings,
}

/// Reads a save's body, as stored, and checks it against `header`. `check_rules` sees the rules
/// before anything else is decoded, and can refuse them.
pub(super) fn decode_body(
    header: &Header,
    body: &[u8],
    check_rules: impl FnOnce(&SavedRules) -> Result<(), StoreError>,
) -> Result<WorldSave, StoreError> {
    if crc32fast::hash(body) != header.body_crc32 {
        return Err(corrupt("its contents don't match their checksum"));
    }
    let mut raw = Vec::new();
    ZlibDecoder::new(body)
        .read_to_end(&mut raw)
        .map_err(|error| corrupt(format!("its contents can't be decompressed: {error}")))?;
    let mut reader = Reader(&raw);

    let (x, z) = (reader.u32()?, reader.u32()?);
    let (bottom, top) = (reader.i32()?, reader.i32()?);
    let floor = reader.flag("floor protection")?;
    let valid = 1..=sim::MAX_WRAP_CHUNKS;
    if !valid.contains(&x)
        || !valid.contains(&z)
        || bottom >= top
        || bottom % sim::CHUNK_SIZE as i32 != 0
        || top % sim::CHUNK_SIZE as i32 != 0
    {
        return Err(corrupt("invalid Planet dimensions"));
    }
    let mut bounds = sim::Bounds::wrapped(x, z).with_vertical_limits(bottom, top);
    if floor {
        bounds = bounds.with_floor();
    }
    let rules = reader.rules()?;
    if floor {
        for table in [&rules.generator_elements, &rules.elements] {
            table
                .check_bedrock()
                .map_err(|err| corrupt(err.to_string()))?;
        }
    }
    check_rules(&rules)?;
    let player = reader.player()?;
    let checkpoint = reader.checkpoint(&rules.elements)?;
    let survival = match header.mode {
        GameMode::Sandbox => None,
        GameMode::Survival => {
            let spawn = CellPos::new(reader.i32()?, reader.i32()?, reader.i32()?);
            let mut state = crate::sim_bridge::SurvivalState::new(spawn);
            if header.format >= VITALS_FORMAT {
                state.vitals = reader.vitals()?;
            }
            if header.format >= 6 {
                let inventory = &mut state.inventory;
                let cells = reader.cells(&rules.elements)?;
                if cells.len() != inventory.slots.len() {
                    return Err(corrupt("invalid Inventory length"));
                }
                for (slot, cell) in inventory.slots.iter_mut().zip(cells) {
                    if cell == Cell::VACUUM {
                        continue;
                    }
                    if cell.mass_grams == 0
                        || !cell.temperature_k.is_finite()
                        || cell.temperature_k < 0.0
                        || cell.element == sim::ElementId::VACUUM
                    {
                        return Err(corrupt("invalid Inventory Cell"));
                    }
                    *slot = Some(cell);
                }
                if header.format < KEYLESS_HOTBAR_FORMAT {
                    // The nine old key bindings, dropped: keys 1–9 now select slots 0–8.
                    reader.take(9)?;
                }
                inventory.selected = reader.u8()?;
                inventory.grams = reader.u32()?;
                if inventory.selected >= sim::HOTBAR_SLOTS || inventory.grams == 0 {
                    return Err(corrupt("invalid Inventory selection"));
                }
            }
            Some(state)
        }
    };
    let mut sandbox_body = crate::sim_bridge::SandboxBody::default();
    if header.mode == GameMode::Sandbox && header.format >= 7 {
        sandbox_body.health = reader.u32()?;
        sandbox_body.temperature_k = reader.f32()?;
        if sandbox_body.health > 100 || !(0.0..=10000.0).contains(&sandbox_body.temperature_k) {
            return Err(corrupt("invalid Sandbox body"));
        }
    }
    if !reader.0.is_empty() {
        return Err(corrupt("its contents run on past the checkpoint"));
    }
    let SavedRules {
        generator_elements,
        elements,
        settings,
    } = rules;
    Ok(WorldSave {
        capture: SimCapture {
            sandbox_body,
            daylight: header.daylight,
            survival,
            checkpoint,
            elements,
            settings,
            generation: Some(Generation {
                seed: header.seed,
                bounds,
                elements: generator_elements,
            }),
        },
        player,
    })
}

/// Writes a body's fields.
#[derive(Default)]
struct Writer(Vec<u8>);

/// Checks the immutable generation inputs at the start of the compressed body without
/// decoding the previous checkpoint on every autosave.
///
/// The generator's Elements are compared as a table, not as text: a save from before an Element
/// property existed leaves it out of its RON and reads it back at its default (step 45's
/// Viscosity), so the same table can be worded differently.
pub(super) fn check_generation(body: impl Read, generation: &Generation) -> Result<(), StoreError> {
    let mut planet = Writer::default();
    planet.planet(&generation.bounds);
    let mut stored = ZlibDecoder::new(body);
    let mut stored_planet = vec![0; planet.0.len()];
    let mut len = [0; 4];
    stored
        .read_exact(&mut stored_planet)
        .and_then(|()| stored.read_exact(&mut len))
        .map_err(|err| corrupt(err.to_string()))?;
    if stored_planet != planet.0 {
        return Err(StoreError::GenerationMismatch);
    }
    let len = u32::from_le_bytes(len);
    let mut text = Vec::new();
    stored
        .take(u64::from(len))
        .read_to_end(&mut text)
        .map_err(|err| corrupt(err.to_string()))?;
    if text.len() != len as usize {
        return Err(corrupt("its contents end too soon"));
    }
    let text = std::str::from_utf8(&text).map_err(|_| corrupt("its text isn't UTF-8"))?;
    let elements = ElementTable::from_ron(text).map_err(|error| {
        corrupt(format!(
            "the Elements its terrain comes from are invalid: {error}"
        ))
    })?;
    if elements != generation.elements {
        return Err(StoreError::GenerationMismatch);
    }
    Ok(())
}

impl Writer {
    fn generation(&mut self, generation: &Generation) {
        self.planet(&generation.bounds);
        self.text(&generation.elements.to_ron());
    }

    /// The Planet's geometry, which a World keeps from its creation.
    fn planet(&mut self, bounds: &sim::Bounds) {
        let [x, z] = bounds.wrap_chunks().expect("validated Planet geometry");
        self.u32(x);
        self.u32(z);
        self.i32(bounds.bottom_y());
        self.i32(bounds.top_y());
        self.u8(u8::from(bounds.floor_y().is_some()));
    }

    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn i32(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn f32(&mut self, value: f32) {
        self.u32(value.to_bits());
    }

    fn len(&mut self, len: usize) {
        self.u32(u32::try_from(len).expect("fewer than 2³² items"));
    }

    fn text(&mut self, text: &str) {
        self.len(text.len());
        self.0.extend_from_slice(text.as_bytes());
    }

    fn player(&mut self, player: &PlayerState) {
        let PlayerState { body, yaw, pitch } = *player;
        let Body {
            feet,
            velocity,
            mode,
            grounded,
        } = body;
        for value in feet.to_array().into_iter().chain(velocity.to_array()) {
            self.f32(value);
        }
        self.f32(yaw);
        self.f32(pitch);
        self.u8(match mode {
            MoveMode::Walk => 0,
            MoveMode::Fly => 1,
        });
        self.u8(u8::from(grounded));
    }

    fn vitals(&mut self, vitals: &Vitals) {
        let Vitals {
            health,
            temperature_k,
            ticks_until_breath,
            ticks_without_breath,
            pending_exhale_grams,
        } = *vitals;
        self.u32(health);
        self.f32(temperature_k);
        self.u32(ticks_until_breath);
        self.u32(ticks_without_breath);
        self.u32(pending_exhale_grams);
    }

    fn checkpoint(&mut self, checkpoint: &Checkpoint) {
        let Checkpoint {
            element_names,
            focus,
            placement_min,
            placement_chunks,
            tick_count,
            mass_lost_to_space_grams,
            chunks,
        } = checkpoint;
        self.len(element_names.len());
        for name in element_names {
            self.text(name);
        }
        for value in [focus.x, focus.y, focus.z] {
            self.i32(value);
        }
        self.chunk_pos(*placement_min);
        for value in placement_chunks {
            self.u32(*value);
        }
        self.u64(*tick_count);
        // Retired in step 56, but kept so the layout doesn't change: the simulation writes 0.
        self.u64(*mass_lost_to_space_grams);
        self.len(chunks.len());
        for (&pos, chunk) in chunks {
            self.chunk_pos(pos);
            self.u8(u8::from(chunk.settled));
            match &chunk.contents {
                ChunkContents::Generated => self.u8(0),
                ChunkContents::Vacuum => self.u8(1),
                ChunkContents::Cells(cells) => {
                    self.u8(2);
                    self.cells(cells);
                }
            }
        }
    }

    fn chunk_pos(&mut self, pos: ChunkPos) {
        for value in [pos.x, pos.y, pos.z] {
            self.i32(value);
        }
    }

    /// The Cells a field at a time, so each field's runs of equal values compress.
    fn cells(&mut self, cells: &[Cell]) {
        self.len(cells.len());
        self.0.reserve(cells.len() * CELL_BYTES);
        for cell in cells {
            self.0
                .extend_from_slice(&cell.element.index().to_le_bytes());
        }
        for cell in cells {
            self.u32(cell.mass_grams);
        }
        for cell in cells {
            self.f32(cell.temperature_k);
        }
    }
}

/// The bytes one Cell takes: a u16 Element index, a u32 Mass and an f32 temperature.
const CELL_BYTES: usize = 2 + 4 + 4;

/// Reads a body's fields, failing with [`StoreError::Corrupt`] where they run out or make no
/// sense.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], StoreError> {
        if self.0.len() < len {
            return Err(corrupt("its contents end too soon"));
        }
        let (taken, rest) = self.0.split_at(len);
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], StoreError> {
        Ok(self.take(N)?.try_into().expect("N bytes"))
    }

    fn u8(&mut self) -> Result<u8, StoreError> {
        Ok(self.array::<1>()?[0])
    }

    fn u32(&mut self) -> Result<u32, StoreError> {
        self.array().map(u32::from_le_bytes)
    }

    fn i32(&mut self) -> Result<i32, StoreError> {
        self.array().map(i32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, StoreError> {
        self.array().map(u64::from_le_bytes)
    }

    fn f32(&mut self) -> Result<f32, StoreError> {
        self.u32().map(f32::from_bits)
    }

    fn flag(&mut self, what: &str) -> Result<bool, StoreError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(corrupt(format!("{what} is {other}, neither 0 nor 1"))),
        }
    }

    /// A count of items at least `item_bytes` long each, checked against what's left, so a
    /// damaged count can't ask for more memory than the body could fill.
    fn len(&mut self, item_bytes: usize) -> Result<usize, StoreError> {
        let len = self.u32()? as usize;
        if len.saturating_mul(item_bytes) > self.0.len() {
            return Err(corrupt("its contents end too soon"));
        }
        Ok(len)
    }

    fn text(&mut self) -> Result<&'a str, StoreError> {
        let len = self.len(1)?;
        std::str::from_utf8(self.take(len)?).map_err(|_| corrupt("its text isn't UTF-8"))
    }

    fn rules(&mut self) -> Result<SavedRules, StoreError> {
        let generator_elements = ElementTable::from_ron(self.text()?).map_err(|error| {
            corrupt(format!(
                "the Elements its terrain comes from are invalid: {error}"
            ))
        })?;
        let elements = ElementTable::from_ron(self.text()?).map_err(|error| {
            corrupt(format!(
                "the Elements it was simulated with are invalid: {error}"
            ))
        })?;
        let settings: SimSettings = ron::from_str(self.text()?)
            .map_err(|error| corrupt(format!("its simulation settings are unreadable: {error}")))?;
        settings
            .validate()
            .map_err(|error| corrupt(format!("its simulation settings are invalid: {error}")))?;
        Ok(SavedRules {
            generator_elements,
            elements,
            settings,
        })
    }

    fn player(&mut self) -> Result<PlayerState, StoreError> {
        let mut vector = || -> Result<_, StoreError> {
            Ok(bevy::math::Vec3::new(self.f32()?, self.f32()?, self.f32()?))
        };
        let feet = vector()?;
        let velocity = vector()?;
        let yaw = self.f32()?;
        let pitch = self.f32()?;
        let mode = match self.u8()? {
            0 => MoveMode::Walk,
            1 => MoveMode::Fly,
            other => return Err(corrupt(format!("the player's movement mode is {other}"))),
        };
        let grounded = self.flag("whether the player is grounded")?;
        Ok(PlayerState {
            body: Body {
                feet,
                velocity,
                mode,
                grounded,
            },
            yaw,
            pitch,
        })
    }

    fn vitals(&mut self) -> Result<Vitals, StoreError> {
        Ok(Vitals {
            health: self.u32()?,
            temperature_k: self.f32()?,
            ticks_until_breath: self.u32()?,
            ticks_without_breath: self.u32()?,
            pending_exhale_grams: self.u32()?,
        })
    }

    /// The checkpoint, whose Cells hold Elements of `elements`.
    fn checkpoint(&mut self, elements: &ElementTable) -> Result<Checkpoint, StoreError> {
        let names = self.len(4)?;
        let element_names = (0..names)
            .map(|_| self.text().map(str::to_owned))
            .collect::<Result<_, _>>()?;
        let focus = CellPos::new(self.i32()?, self.i32()?, self.i32()?);
        let placement_min = self.chunk_pos()?;
        let placement_chunks = [self.u32()?, self.u32()?, self.u32()?];
        let tick_count = self.u64()?;
        // Retired in step 56: an older save's value is read, and restoring ignores it.
        let mass_lost_to_space_grams = self.u64()?;
        // Position, Settled flag and kind of contents: 14 bytes.
        let count = self.len(14)?;
        let mut chunks = std::collections::BTreeMap::new();
        for _ in 0..count {
            let pos = self.chunk_pos()?;
            let settled = self.flag("whether a Chunk is Settled")?;
            let contents = match self.u8()? {
                0 => ChunkContents::Generated,
                1 => ChunkContents::Vacuum,
                2 => ChunkContents::Cells(self.cells(elements)?),
                other => return Err(corrupt(format!("a Chunk's contents are of kind {other}"))),
            };
            if chunks
                .insert(pos, ChunkCheckpoint { contents, settled })
                .is_some()
            {
                return Err(corrupt("a Chunk is listed twice"));
            }
        }
        Ok(Checkpoint {
            element_names,
            focus,
            placement_min,
            placement_chunks,
            tick_count,
            mass_lost_to_space_grams,
            chunks,
        })
    }

    fn chunk_pos(&mut self) -> Result<ChunkPos, StoreError> {
        Ok(ChunkPos::new(self.i32()?, self.i32()?, self.i32()?))
    }

    fn cells(&mut self, elements: &ElementTable) -> Result<Vec<Cell>, StoreError> {
        let len = self.len(CELL_BYTES)?;
        let indices = self.take(len * 2)?;
        let masses = self.take(len * 4)?;
        let temperatures = self.take(len * 4)?;
        indices
            .chunks_exact(2)
            .zip(masses.chunks_exact(4))
            .zip(temperatures.chunks_exact(4))
            .map(|((index, mass), temperature)| {
                let index = u16::from_le_bytes(index.try_into().expect("2 bytes"));
                let element = elements.id_at(index).ok_or_else(|| {
                    corrupt(format!(
                        "a Cell holds Element #{index}, which isn't in its table"
                    ))
                })?;
                Ok(Cell {
                    element,
                    mass_grams: u32::from_le_bytes(mass.try_into().expect("4 bytes")),
                    temperature_k: f32::from_bits(u32::from_le_bytes(
                        temperature.try_into().expect("4 bytes"),
                    )),
                })
            })
            .collect()
    }
}
