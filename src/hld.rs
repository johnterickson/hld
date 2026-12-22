use crate::cli::*;
use crate::error::{GlobResultExt, IOResultExt, Result};
use crate::strategy::Strategy;
use blake3::{Hash, Hasher};
use fs2::FileExt;
use itertools::chain;
use rayon::prelude::*;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::fs;
use std::fs::File;
use std::io;
use std::os::unix::fs as ufs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;
use std::vec::Vec;

/// compute the digest of a file
fn file_digest(path: &Path) -> Result<Hash> {
    debug!("computing digest of {}", path.display());
    let mut file = fs::File::open(path).path_ctx(path)?;
    let mut hasher = Hasher::new();
    io::copy(&mut file, &mut hasher).path_ctx(path)?;
    Ok(hasher.finalize())
}

// /// print the file digests
// fn print_digests(paths: &[PathBuf]) -> Result<()> {
//     for path in paths {
//         let sha1 = file_digest(&path)?;
//         println!("{}  {}", sha1, path.display());
//     }
//     println!("{:?}", find_file_duplicates(paths));
//     Ok(())
// }

/// find the duplicates in the provided paths
fn find_file_duplicates<'a>(
    config: &Config,
    paths: &'a [PathBuf],
    caches: &'a [PathBuf],
) -> Result<Vec<Vec<&'a PathBuf>>> {
    let cache = update_cache(config, caches)?;

    // get some metadata and filter out the empty files
    let mut path_inos: Vec<(&'a PathBuf, (u64, u64), u64)> = Vec::new();
    for path in chain(caches, paths) {
        let metadata = fs::metadata(path).path_ctx(path)?;
        if metadata.len() > 0 {
            path_inos.push((path, inos_m(&metadata), metadata.len()));
        }
    }

    // Group paths by inode, preserving first-occurrence order.
    let mut groups: Vec<((u64, u64), u64, Vec<&'a PathBuf>)> = Vec::new();
    let mut group_index: HashMap<(u64, u64), usize> = HashMap::new();
    for &(path, inode, size) in &path_inos {
        if let Some(&index) = group_index.get(&inode) {
            groups[index].2.push(path);
        } else {
            group_index.insert(inode, groups.len());
            groups.push((inode, size, vec![path]));
        }
    }

    // Only inodes sharing a size with at least one other distinct
    // inode can have a duplicate; unique sizes need no digest.
    // Skip semantic: a size belonging to a single distinct inode is
    // never opened or hashed, so an unreadable file with a unique
    // size no longer errors (it is simply not a duplicate candidate).
    let mut size_counts: HashMap<u64, usize> = HashMap::new();
    for (_, size, _) in &groups {
        *size_counts.entry(*size).or_default() += 1;
    }
    let candidate_groups: Vec<((u64, u64), Vec<&'a PathBuf>)> = groups
        .into_iter()
        .filter(|(_, size, _)| size_counts[size] >= 2)
        .map(|(inode, _, paths)| (inode, paths))
        .collect();

    // Hash one representative per candidate inode group, reusing a
    // cached digest from any path in the group when available.
    let group_digests = candidate_groups
        .par_iter()
        .map(|(_, paths)| -> Result<Hash> {
            match paths.iter().find_map(|path| cache.get(*path).copied()) {
                Some(digest) => Ok(digest),
                None => file_digest(paths[0]),
            }
        })
        .collect::<Result<Vec<Hash>>>()?;

    // Emit digests in `path_inos` (chain(caches, paths)) order,
    // looking each path's digest up by inode, rather than expanding
    // group by group. This preserves the original path order (and
    // hence which path is `dup[0]`) even when hardlinks interleave
    // with other inodes.
    let inode_digests: HashMap<(u64, u64), Hash> = candidate_groups
        .iter()
        .map(|(inode, _)| *inode)
        .zip(group_digests)
        .collect();
    let mut digests: Vec<(&'a PathBuf, Hash)> = Vec::new();
    for (path, inode, _) in &path_inos {
        if let Some(digest) = inode_digests.get(inode) {
            digests.push((*path, *digest));
        }
    }

    // merge the digests in a hashmap
    let mut res = hashmap! {};
    for (path, digest) in digests {
        res.entry(digest).or_insert_with(Vec::new).push(path);
    }

    // then just keep the paths with duplicates
    Ok(res
        .into_iter()
        .filter(|(_, v)| v.len() >= 2)
        .map(|(_, v)| v)
        .collect())
}

fn update_cache(config: &Config, paths: &[PathBuf]) -> Result<HashMap<PathBuf, Hash>> {
    // No cache globs and no explicit clear: skip cache setup entirely.
    // Documented side effects (not fixed here):
    // - A --cache glob that matches nothing is conflated with no --cache
    //   glob by paths.is_empty(), so it now behaves like no --cache (no
    //   prune/warm).
    // - Plain runs with no cache globs no longer opportunistically prune
    //   stale entries. With --clear-cache and no cache globs, today's
    //   behaviour is preserved (create the cache dir/lock and lock it, but
    //   do not read or rewrite the cache).
    if paths.is_empty() && !config.clear_cache {
        return Ok(HashMap::new());
    }

    // locking the cache
    let cache_dir = config.cache_path.parent().unwrap().to_owned();
    fs::create_dir_all(&cache_dir).path_ctx(&cache_dir)?;
    let lock_path = config.cache_path.with_extension("lock");
    let lock_file = File::create(&lock_path).path_ctx(&lock_path)?;
    lock_file.lock_exclusive().path_ctx(&lock_path)?;

    let cache: HashMap<PathBuf, Hash> = if config.clear_cache {
        hashmap! {}
    } else {
        File::open(&config.cache_path)
            .ok()
            .map_or_else(HashMap::new, |reader| {
                debug!("reading cache");
                bincode::deserialize_from(io::BufReader::new(reader)).unwrap_or_default()
            })
    };
    let original_cache_size = cache.len();

    // remove dead entries
    let mut live_cache: HashMap<_, _> = cache
        .into_iter()
        .collect::<Vec<(_, _)>>()
        .par_iter()
        .cloned()
        .filter(|(path, _)| path.exists())
        .collect();
    let live_cache_size = live_cache.len();
    let updated = original_cache_size != live_cache_size;

    // compute the digest for the entries not already there
    let new_digests = paths
        .par_iter()
        .map(|path| {
            let digest = live_cache
                .get(path)
                .map_or_else(|| file_digest(path), |d| Ok(*d))?;
            Ok((path.clone(), digest))
        })
        .collect::<Result<HashMap<_, _>>>()?;

    live_cache.extend(new_digests.clone());
    let updated = updated || live_cache_size != live_cache.len();

    if updated {
        debug!("saving updated cache with {} entries", live_cache.len());
        if !config.dry_run {
            let output_file = File::create(&config.cache_path).path_ctx(&config.cache_path)?;
            bincode::serialize_into(io::BufWriter::new(&output_file), &live_cache)?;
        }
    }

    // unlock the cache
    FileExt::unlock(&lock_file).path_ctx(&config.cache_path)?;

    Ok(new_digests)
}

/// find the duplicated files and replace them with links
pub fn hardlink_deduplicate(config: &Config, paths: &[PathBuf], caches: &[PathBuf]) -> Result<()> {
    let dups = find_file_duplicates(config, paths, caches)?;
    let mut dedup_size: u64 = 0;
    let mut dedup_files: usize = 0;
    for dup in dups {
        // only the links actually performed - or that would be performed in a
        // dry run - are accounted for
        let (size, files) = file_hardlinks(config, dup[0], &dup[1..])?;
        dedup_size += size;
        dedup_files += files;
    }
    debug!("{dedup_size} bytes saved");
    debug!("{dedup_files} files deduplicated");
    info!(
        "{} saved in the deduplication of {} files",
        pretty_bytes::converter::convert(dedup_size as f64),
        dedup_files
    );
    Ok(())
}

/// link the `hardlinks` files to `path`. Returns the number of bytes saved and
/// the number of links performed - or that would be performed in a dry run.
/// Each link is accounted for with the size of `path`, the source of the link
/// (the first duplicate found, which is authoritative for the group): it is the
/// file whose space is shared. Candidates already pointing to the same inode,
/// or on another device, are skipped and accounted for as zero.
fn file_hardlinks(config: &Config, path: &Path, hardlinks: &[&PathBuf]) -> Result<(u64, usize)> {
    let metadata = fs::metadata(path).path_ctx(path)?;
    let inode = inos_m(&metadata);
    let mut saved_bytes: u64 = 0;
    let mut linked_files: usize = 0;
    for hardlink in hardlinks {
        // one stat per candidate link: it provides both the inode used for
        // the classification below and, for the strategies creating a new
        // inode, the attributes to restore. In a dry run, no attribute
        // restore is done, so no extra stat is needed either
        let link_metadata = fs::metadata(hardlink).path_ctx(hardlink)?;
        let hinode = inos_m(&link_metadata);
        if hinode != inode && hinode.0 == inode.0 {
            debug!(
                "{}ing {} and {}",
                config.strategy,
                path.display(),
                hardlink.display(),
            );
            if !config.dry_run {
                std::fs::remove_file(hardlink).path_ctx(hardlink)?;
                match config.strategy {
                    Strategy::SymLink => ufs::symlink(path, hardlink).path_ctx(path)?,
                    Strategy::HardLink => fs::hard_link(path, hardlink).path_ctx(path)?,
                    Strategy::RefLink => reflink_copy::reflink(path, hardlink).path_ctx(path)?,
                }
                // Attribute policy: with HardLink, the link shares the inode
                // of `path` (the first duplicate found), which is authoritative
                // for the file attributes. Restoring the attributes of the
                // removed duplicate would rewrite them on the source file
                // itself, so it is skipped. With SymLink and RefLink, a new
                // inode is created and the attributes of the removed duplicate
                // are restored (note that fs::set_permissions follows symlinks,
                // while set_symlink_file_times does not).
                if config.strategy != Strategy::HardLink {
                    restore_file_attributes(hardlink, &link_metadata)?;
                }
            }
            saved_bytes += metadata.len();
            linked_files += 1;
        } else {
            debug!(
                "{} and {} are already {}ed",
                path.display(),
                hardlink.display(),
                config.strategy,
            );
        }
    }
    Ok((saved_bytes, linked_files))
}

fn restore_file_attributes(path: &Path, metadata: &fs::Metadata) -> Result<()> {
    let atime = filetime::FileTime::from_last_access_time(metadata);
    let mtime = filetime::FileTime::from_last_modification_time(metadata);
    filetime::set_symlink_file_times(path, atime, mtime).path_ctx(path)?;
    fs::set_permissions(path, metadata.permissions()).path_ctx(path)?;
    Ok(())
}

pub fn glob_to_files(globs: &[String]) -> Result<Vec<PathBuf>> {
    let res = globs
        .par_iter()
        .map(|glob| {
            let mut res = VecDeque::new();
            for path in glob::glob(glob).glob_ctx(glob)? {
                let path = path?;
                if path
                    .symlink_metadata()
                    .path_ctx(&path)?
                    .file_type()
                    .is_file()
                {
                    res.push_back(path);
                }
            }
            Ok(res)
        })
        .collect::<Result<Vec<VecDeque<PathBuf>>>>()?;
    let mut res: Vec<PathBuf> = res.iter().flatten().cloned().collect();
    res.par_sort();
    res.dedup();
    Ok(res)
}

/// returns the inodes of the partition and of the file, from its metadata
fn inos_m(metadata: &fs::Metadata) -> (u64, u64) {
    (metadata.dev(), metadata.ino())
}
