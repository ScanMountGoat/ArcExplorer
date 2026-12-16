use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use anyhow::Context;
use gpui_kit::SharedString;
use indexmap::IndexSet;
use rayon::prelude::*;
use smash_arc::{
    ArcFile, ArcLookup, FileDataIdx, FileNode, GLOBAL_LABELS, Hash40, Region, SearchCache,
};
use tracing::info;

use crate::preferences::IntegerDisplayFormat;

pub const ROOT_PATH: &str = "/";

pub struct ArcData {
    pub arc: ArcFile,
    pub search_cache: SearchCache,
    pub file_path: String,
    pub shared_file_cache: HashMap<smash_arc::FileDataIdx, Vec<Hash40>>,
}

impl ArcData {
    pub fn from_path<P: AsRef<std::path::Path>>(path: P, region: Region) -> anyhow::Result<Self> {
        let path = path.as_ref();
        let start = std::time::Instant::now();
        let arc = ArcFile::open(path)?;
        info!(
            "Opened ARC from {} in {:?}",
            path.display(),
            start.elapsed()
        );

        Ok(Self::from_arc(
            path.to_string_lossy().to_string(),
            arc,
            region,
        ))
    }

    pub fn from_ip_address(ip: &str, region: Region) -> anyhow::Result<Self> {
        // The port is set by the skyline plugin:
        // https://github.com/jam1garner/arc-network/blob/41e5fbeb440cff2a836967b2073ec59dc1bb17d5/src/lib.rs#L6
        let start = std::time::Instant::now();
        let arc = ArcFile::open_over_network((ip, 43022))?;
        info!("Connected to ARC at {ip} in {:?}", start.elapsed());

        Ok(Self::from_arc(ip.to_string(), arc, region))
    }

    fn from_arc(file_path: String, arc: ArcFile, region: Region) -> Self {
        let search_cache = arc.generate_search_cache();
        let shared_file_cache = generated_shared_file_cache(&arc, region);

        Self {
            arc,
            search_cache,
            file_path,
            shared_file_cache,
        }
    }

    pub fn extract_all_files(&self, output_folder: &str, region: Region) -> anyhow::Result<usize> {
        // TODO: do this without recursion by iterating over paths?
        self.extract_file(output_folder, ROOT_PATH, region)
    }

    pub fn extract_file(
        &self,
        output_folder: &str,
        file_path_in_arc: &str,
        region: Region,
    ) -> anyhow::Result<usize> {
        // Remove invalid characters like the ":" from "stream:".
        let safe_path = os_safe_path(file_path_in_arc);
        // Normalize the path separators to match the OS.
        let full_path: PathBuf = Path::new(output_folder)
            .join(safe_path)
            .components()
            .collect();

        let mut count = 0;

        // Assume nodes without file data are directories.
        match self.arc.get_file_contents(file_path_in_arc, region) {
            Ok(file_data) => {
                if let Some(parent) = full_path.parent() {
                    std::fs::create_dir_all(parent).with_context(|| {
                        format!("Failed to generate output folder {}", parent.display())
                    })?;
                }
                std::fs::write(&full_path, file_data)
                    .with_context(|| format!("Failed to write data to {}", full_path.display()))?;

                count += 1;
            }
            Err(_) => {
                // Extract directories recursively.
                // TODO: Is it faster to collect paths and extract in parallel?
                if let Some(children) = load_files(&self.arc, file_path_in_arc, true, region) {
                    for child in &children {
                        // TODO: Allow extraction to continue if one file files?
                        let child_count = self.extract_file(output_folder, child.path(), region)?;
                        count += child_count;
                    }
                }
            }
        }

        Ok(count)
    }
}

#[derive(Debug, Clone)]
pub enum FileNodeInfo {
    Folder {
        hash: Hash40,
        name: SharedString,
        path: SharedString,
    },
    File {
        hash: Hash40,
        name: SharedString,
        path: SharedString,
        offset: u64,
        description: SharedString,
        is_compressed: bool,
        is_regional: bool,
        is_localized: bool,
        is_shared: bool,
        compressed_size: u64,
        decompressed_size: u64,
    },
}

impl FileNodeInfo {
    pub fn name(&self) -> &str {
        match self {
            FileNodeInfo::Folder { name, .. } => name,
            FileNodeInfo::File { name, .. } => name,
        }
    }

    pub fn path(&self) -> &str {
        match self {
            FileNodeInfo::Folder { path, .. } => path,
            FileNodeInfo::File { path, .. } => path,
        }
    }

    pub fn description(&self) -> &str {
        match self {
            FileNodeInfo::Folder { .. } => "",
            FileNodeInfo::File { description, .. } => description,
        }
    }

    pub fn compressed_size(&self) -> u64 {
        match self {
            FileNodeInfo::Folder { .. } => 0,
            FileNodeInfo::File {
                compressed_size, ..
            } => *compressed_size,
        }
    }

    pub fn decompressed_size(&self) -> u64 {
        match self {
            FileNodeInfo::Folder { .. } => 0,
            FileNodeInfo::File {
                decompressed_size, ..
            } => *decompressed_size,
        }
    }

    pub fn format_compressed_size(&self, display_format: IntegerDisplayFormat) -> String {
        match self {
            FileNodeInfo::Folder { .. } => String::new(),
            FileNodeInfo::File {
                compressed_size, ..
            } => format_size_in_bytes(*compressed_size, display_format),
        }
    }

    pub fn format_decompressed_size(&self, display_format: IntegerDisplayFormat) -> String {
        match self {
            FileNodeInfo::Folder { .. } => String::new(),
            FileNodeInfo::File {
                decompressed_size, ..
            } => format_size_in_bytes(*decompressed_size, display_format),
        }
    }

    pub fn is_regional(&self) -> bool {
        match self {
            FileNodeInfo::Folder { .. } => false,
            FileNodeInfo::File { is_regional, .. } => *is_regional,
        }
    }

    pub fn is_shared(&self) -> bool {
        match self {
            FileNodeInfo::Folder { .. } => false,
            FileNodeInfo::File { is_shared, .. } => *is_shared,
        }
    }

    pub fn shared_files(&self, arc: &ArcData, region: Region) -> Vec<SharedString> {
        match self {
            FileNodeInfo::Folder { .. } => Vec::new(),
            FileNodeInfo::File { hash, .. } => {
                if let Some(file_data_index) = file_data_index(&arc.arc, *hash, region) {
                    let hashes = &arc.shared_file_cache[&file_data_index];
                    let mut files: Vec<_> = files_from_hashes(&arc.arc, hashes, region)
                        .into_iter()
                        .map(|f| f.path().into())
                        .collect();

                    // Use alphabetical order for consistent ordering.
                    files.sort();

                    files
                } else {
                    Vec::new()
                }
            }
        }
    }
}

fn file_data_index(arc: &ArcFile, hash: Hash40, region: Region) -> Option<FileDataIdx> {
    if let Ok(file_info) = arc.get_file_info_from_hash(hash) {
        let file_in_folder = arc.get_file_in_folder(file_info, region);
        Some(file_in_folder.file_data_index)
    } else {
        None
    }
}

fn generated_shared_file_cache(
    arc: &ArcFile,
    region: Region,
) -> HashMap<smash_arc::FileDataIdx, Vec<Hash40>> {
    // Use a parallel map-reduce to quickly group hashes with the same file data index.
    // This speeds up finding the shared files later compared to doing a lookup for each file.
    // https://github.com/jam1garner/smash-arc/blob/23418af7e58dba2c0bb2aafc1341e230643c3da9/src/lookups.rs#L206-L233
    arc.get_file_hash_to_path_index()
        .par_iter()
        .fold(HashMap::new, |mut map: HashMap<_, Vec<_>>, hash_to_path| {
            let hash = hash_to_path.hash40();
            if let Some(file_data_index) = file_data_index(arc, hash, region) {
                map.entry(file_data_index).or_default().push(hash);
                map
            } else {
                map
            }
        })
        .reduce(HashMap::new, |mut map1, map2| {
            for (key, values) in map2 {
                map1.entry(key).or_default().extend_from_slice(&values);
            }
            map1
        })
}

pub fn load_files(
    arc: &ArcFile,
    path: &str,
    merge_trailing_slash: bool,
    region: Region,
) -> Option<Vec<FileNodeInfo>> {
    // Empty paths should load the root directory instead of no files.
    let path = if path.is_empty() { ROOT_PATH } else { path };

    // Some nodes differ only by a trailing slash like enemy/common and enemy/common/
    if merge_trailing_slash {
        // Preserve order of the nodes in case viewing files without sorting is added later.
        let mut combined_nodes: IndexSet<FileNode> = IndexSet::new();

        // Assume separators have already been normalized to a single "/".
        let path_without_slash = path.trim_end_matches("/");

        if let Some(nodes) = arc.get_dir_listing(path_without_slash) {
            combined_nodes.extend(nodes);
        }

        let path_with_slash = path_without_slash.to_string() + "/";
        if let Some(nodes) = arc.get_dir_listing(path_with_slash.as_str()) {
            combined_nodes.extend(nodes);
        }

        // Don't add two nodes with paths differing by a trailing slash.
        let mut paths = IndexSet::new();
        let mut files = Vec::new();
        for node in combined_nodes {
            let file = load_file_node(arc, node, region);
            if paths.insert(file.path().trim_end_matches("/").to_string()) {
                files.push(file);
            }
        }

        Some(files)
    } else {
        let nodes = arc.get_dir_listing(path)?;
        Some(
            nodes
                .iter()
                .map(|f| load_file_node(arc, *f, region))
                .collect(),
        )
    }
}

fn load_file_node(arc: &ArcFile, f: FileNode, region: Region) -> FileNodeInfo {
    match f {
        FileNode::Dir(hash) => folder_info(hash),
        FileNode::File(hash) => file_info(arc, hash, region),
    }
}

fn file_info(arc: &ArcFile, hash: Hash40, region: Region) -> FileNodeInfo {
    if let Ok(info) = arc.get_file_metadata(hash, region) {
        let (path, name, extension) = if info.is_stream {
            let stream_file_path = hash_name(info.path_hash);
            let stream_file_name = Path::new(&stream_file_path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            // ARC extensions don't contain the '.' at the beginning.
            let stream_file_extension = Path::new(&stream_file_path)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            (stream_file_path, stream_file_name, stream_file_extension)
        } else {
            // Recreate the absolute hash from the filename and parent directory.
            // This allows for using the smaller hash file.
            let parent = hash_name(info.parent_hash);
            let name = hash_name(info.file_name_hash);
            let extension = hash_name(info.ext_hash);

            // Always combine the parent and file name to get the full path.
            // Both hashes present: "a/b/c/d.ext"
            // Parent missing: "0x..../d.ext"
            // File missing: "a/b/c/0x..."
            let path = Path::new(&parent).join(&name).to_string_lossy().to_string();
            (path, name, extension)
        };

        FileNodeInfo::File {
            hash,
            name: name.into(),
            path: path.into(),
            offset: info.offset,
            description: ext_description(&extension).into(),
            is_compressed: info.is_compressed,
            is_regional: info.is_regional,
            is_localized: info.is_localized,
            is_shared: info.is_shared,
            compressed_size: info.comp_size,
            decompressed_size: info.decomp_size,
        }
    } else {
        // TODO: How to handle missing data.
        FileNodeInfo::File {
            hash,
            name: hash_name(hash).into(),
            path: hash_name(hash).into(),
            offset: 0,
            description: "File".into(),
            is_compressed: false,
            is_regional: false,
            is_localized: false,
            is_shared: false,
            compressed_size: Default::default(),
            decompressed_size: Default::default(),
        }
    }
}

fn folder_info(hash: Hash40) -> FileNodeInfo {
    let path: SharedString = hash_name(hash).into();
    let name = Path::new(path.as_str())
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into();
    FileNodeInfo::Folder { hash, name, path }
}

fn ext_description(ext: &str) -> &str {
    match ext {
        "arc" => "SARC Archive",
        "bfotf" => "OpenType Font",
        "bfttf" => "TrueType Font",
        "bin" => "Binary Data",
        "bntx" => "Texture",
        "csb" => "Common Sound Table",
        "eff" => "Effects Container",
        "fnv" => "Fighter Number Volume",
        "h264" => "MPEG-4 Video",
        "lc" => "Compiled Lua Script",
        "lvd" => "Stage Level Data",
        "msbt" => "Message Text",
        "nro" => "Executable/lua2cpp Moveset",
        "nuanmb" => "Animation Data",
        "nufxlb" => "Shader Data",
        "nuhlpb" => "Helper Bone Data",
        "numatb" => "Material Container",
        "numdlb" => "Model Data",
        "numshb" => "Mesh Data",
        "numshexb" => "Mesh Extension Data",
        "nus3audio" => "Sound Banks",
        "nus3bank" => "Sound Banks",
        "nus3conf" => "nus3conf",
        "nushdb" => "Compiled Shader",
        "nusktb" => "Model Skeleton",
        "nusrcmdlb" => "nusrcmdlb",
        "nurpdb" => "Render Pass Data",
        "nutexb" => "Texture",
        "prc" => "Parameters",
        "shpc" => "shpc",
        "shpcanim" => "shpcanim",
        "sli" => "Sound Label Info",
        "spt" => "Sound Priority Table",
        "sqb" => "Sequence Bank",
        "stdat" => "Stage Data",
        "stprm" => "Stage Parameters",
        "svt" => "Sound Volume Table",
        "tonelabel" => "Sound Entry Lookup Table",
        "webm" => "Video",
        "xmb" => "Rendering Data",
        _ => "",
    }
}

pub fn search_arc(
    arc: &ArcFile,
    search_cache: &SearchCache,
    search_term: &str,
    region: Region,
) -> Vec<FileNodeInfo> {
    let matches = search_cache.search(search_term, &GLOBAL_LABELS.read(), 2000);
    files_from_hashes(arc, &matches, region)
}

fn files_from_hashes(arc: &ArcFile, hashes: &[Hash40], region: Region) -> Vec<FileNodeInfo> {
    hashes
        .iter()
        .map(|hash| {
            // TODO: Is there a better way to detect files vs folders?
            if arc.get_dir_info_from_hash(hash).is_ok() {
                folder_info(*hash)
            } else {
                file_info(arc, *hash, region)
            }
        })
        .collect()
}

pub fn arc_version(arc: &ArcFile) -> u32 {
    (arc.file_system.fs_header.version & 0xF0000) >> 16
}

pub fn arc_file_count(arc: &ArcFile) -> usize {
    arc.file_system.file_paths.len()
}

fn hash_name(hash: Hash40) -> String {
    hash.global_label()
        .unwrap_or_else(|| format!("{:010X}", hash.0))
}

const GIGABYTE_BYTES: u64 = 1024 * 1024 * 1024;
const MEGABYTE_BYTES: u64 = 1024 * 1024;
const KILOBYTE_BYTES: u64 = 1024;

fn format_size_in_bytes(value: u64, display_format: IntegerDisplayFormat) -> String {
    match display_format {
        IntegerDisplayFormat::Decimal => {
            // Using MB, KB, etc only makes sense for decimal.
            if value > GIGABYTE_BYTES {
                format!("{:.2} GB", value as f64 / GIGABYTE_BYTES as f64)
            } else if value > MEGABYTE_BYTES {
                format!("{:.2} MB", value as f64 / MEGABYTE_BYTES as f64)
            } else {
                format!("{:.2} KB", value as f64 / KILOBYTE_BYTES as f64)
            }
        }
        IntegerDisplayFormat::Hexadecimal => format!("0x{value:0X} bytes"),
        IntegerDisplayFormat::Binary => format!("0b{value:0b} bytes"),
    }
}

pub fn normalize_path(path: &str) -> String {
    // Remove any leading "/" since no full ARC paths have this.
    // The root directory "/" is handled separately when loading files.
    path.replace("\\", "/")
        .replace("//", "/")
        .trim_start_matches("/")
        .into()
}

pub fn os_safe_path(path: &str) -> String {
    // stream: -> stream and prebuilt: -> prebuilt to avoid invalid characters in paths.
    // TODO: also append file extension to uncracked hash paths?
    path.replace(":", "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_sizes_decimal() {
        assert_eq!(
            "0.50 KB",
            format_size_in_bytes(512, IntegerDisplayFormat::Decimal)
        );
        assert_eq!(
            "37.35 KB",
            format_size_in_bytes(38242, IntegerDisplayFormat::Decimal)
        );
        assert_eq!(
            "16.00 MB",
            format_size_in_bytes(16777392, IntegerDisplayFormat::Decimal)
        );
        assert_eq!(
            "1.50 GB",
            format_size_in_bytes(1610612736, IntegerDisplayFormat::Decimal)
        );
    }

    #[test]
    fn format_sizes_hex() {
        assert_eq!(
            "0x200 bytes",
            format_size_in_bytes(512, IntegerDisplayFormat::Hexadecimal)
        );
        assert_eq!(
            "0x9562 bytes",
            format_size_in_bytes(38242, IntegerDisplayFormat::Hexadecimal)
        );
        assert_eq!(
            "0x10000B0 bytes",
            format_size_in_bytes(16777392, IntegerDisplayFormat::Hexadecimal)
        );
        assert_eq!(
            "0x60000000 bytes",
            format_size_in_bytes(1610612736, IntegerDisplayFormat::Hexadecimal)
        );
    }

    #[test]
    fn format_sizes_binary() {
        assert_eq!(
            "0b1000000000 bytes",
            format_size_in_bytes(512, IntegerDisplayFormat::Binary)
        );
    }

    #[test]
    fn normalize_arc_paths() {
        assert_eq!(
            "fighter/mario/model/body/c00/",
            normalize_path(r"/fighter\\mario\\model/body/c00\\")
        );
        assert_eq!("fighter/mario", normalize_path("fighter/mario"));
        assert_eq!("", normalize_path("/"));
    }

    #[test]
    fn os_safe_arc_paths() {
        assert_eq!(
            "prebuilt/final_00.h264",
            os_safe_path("prebuilt:/final_00.h264")
        );
        assert_eq!(
            "stream/movie/c2_howtoplay.webm",
            os_safe_path("stream:/movie/c2_howtoplay.webm")
        );
    }
}
