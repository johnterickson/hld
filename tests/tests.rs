#![allow(clippy::disallowed_names)]
mod common;

use crate::common::*;
use assert_cmd::prelude::*;
use assert_fs::prelude::*;
use filetime::FileTime;
use lipsum::lipsum;
use predicates::prelude::predicate::path::*;
use predicates::prelude::predicate::str::*;
use predicates::prelude::*;
use std::collections::HashMap;
use std::fs;
use std::fs::Permissions;
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::string::ToString;

#[test]
fn empty_run() {
    let _cache_dir = setup_cache_dir();
    hld!()
        .success()
        .stdout(is_empty())
        .stderr(contains("0 B saved in the deduplication of 0 files"));
}

#[test]
fn parallel() {
    let _cache_dir = setup_cache_dir();
    hld!("--log-level", "debug", "--parallel", "5")
        .success()
        .stdout(is_empty())
        .stderr(contains("debug: using 5 threads at most"));
}

#[test]
fn invalid_glob() {
    hld!("foua/[etsin")
        .failure()
        .stdout(is_empty())
        .stderr(contains(
            "error: foua/[etsin: Pattern syntax error near position 5: invalid range pattern",
        ));
}

#[test]
fn deduplication() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    assert_ne!(inos(&foo), inos(&bar));

    hld!(tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        )));

    assert_eq!(inos(&foo), inos(&bar));
}

#[test]
fn dryrun() {
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");

    assert_ne!(inos(&foo), inos(&bar));
    cache_path.assert(missing());

    hld!(
        "--log-level",
        "debug",
        "--cache",
        foo,
        "--cache-path",
        cache_path,
        bar,
        "--dry-run"
    )
    .success()
    .stdout(is_empty())
    .stderr(contains(format!(
        "{} saved in the deduplication of 1 files",
        pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
    )));

    assert_ne!(inos(&foo), inos(&bar));
    cache_path.assert(missing());
}

#[test]
fn unreadable_file() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    // Same size as foo, so bar is a hash candidate and the
    // permission error must still propagate.
    fs::set_permissions(bar.path(), Permissions::from_mode(0o000)).unwrap();

    hld!(tmp.child("*.txt"))
        .failure()
        .stdout(is_empty())
        .stderr(contains(format!(
            "error: {}: Permission denied (os error 13)",
            bar.path().display()
        )));
}

#[test]
fn no_deduplication_different_files() {
    let _cache_dir = setup_cache_dir();
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lipsum(100)).unwrap();
    bar.write_str(&lipsum(101)).unwrap();

    assert_ne!(inos(&foo), inos(&bar));

    hld!(tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(contains("0 B saved in the deduplication of 0 files"));

    assert_ne!(inos(&foo), inos(&bar));
}

#[test]
fn no_deduplication_empty_files() {
    let _cache_dir = setup_cache_dir();
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.touch().unwrap();
    bar.touch().unwrap();

    assert_ne!(inos(&foo), inos(&bar));

    hld!(tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(contains("0 B saved in the deduplication of 0 files"));

    assert_ne!(inos(&foo), inos(&bar));
}

#[test]
fn deduplication_with_cache() {
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");

    assert_ne!(inos(&foo), inos(&bar));
    cache_path.assert(missing());

    // first warm up the cache
    hld!(
        "--log-level",
        "debug",
        "--cache",
        foo,
        "--cache-path",
        cache_path
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains(format!(
            "debug: computing digest of {}",
            foo.path().display()
        ))
        .and(contains("debug: saving updated cache")),
    );

    cache_path.assert(exists());

    // then deduplicate
    hld!(
        "--log-level",
        "debug",
        "--cache",
        foo,
        "--cache-path",
        cache_path,
        bar
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains(format!(
            "debug: hardlinking {} and {}",
            foo.path().display(),
            bar.path().display()
        ))
        .and(contains("debug: saving updated cache").not())
        .and(
            contains(format!(
                "debug: computing digest of {}",
                foo.path().display()
            ))
            .not(),
        )
        .and(contains(format!(
            "debug: computing digest of {}",
            bar.path().display()
        ))),
    );

    assert_eq!(inos(&foo), inos(&bar));
}

#[test]
fn clear_cache() {
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    foo.write_str(&lorem_ipsum).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");

    cache_path.assert(missing());

    // first warm up the cache
    hld!(
        "--log-level",
        "debug",
        "--cache",
        tmp.child("*"),
        "--cache-path",
        cache_path
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains(format!(
            "debug: computing digest of {}",
            foo.path().display()
        ))
        .and(contains("debug: saving updated cache")),
    );

    cache_path.assert(exists());

    // check that the digest is recomputed with --clear-cache
    hld!(
        "--log-level",
        "debug",
        "--cache",
        foo,
        "--cache-path",
        cache_path,
        "--clear-cache"
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains(format!(
            "debug: computing digest of {}",
            foo.path().display()
        ))
        .and(contains("debug: saving updated cache")),
    );
}

#[test]
fn no_cache_globs_skips_cache_setup_and_pruning() {
    let lorem_ipsum = lipsum(100);
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    let lock_path = cache_path.path().with_extension("lock");

    // Seed a large cache containing entries for paths that no longer exist.
    let mut seeded: HashMap<PathBuf, blake3::Hash> = HashMap::new();
    for i in 0..20_000 {
        seeded.insert(
            PathBuf::from(format!("/nonexistent/stale/{i}")),
            blake3::hash(format!("stale-{i}").as_bytes()),
        );
    }
    let output_file = fs::File::create(cache_path.path()).unwrap();
    bincode::serialize_into(&output_file, &seeded).unwrap();
    let before = fs::read(cache_path.path()).unwrap();
    assert!(!lock_path.exists());

    hld!(
        "--log-level",
        "debug",
        "--cache-path",
        cache_path,
        tmp.child("*.txt")
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains("debug: computing digest of")
            .and(contains("debug: reading cache").not())
            .and(contains("debug: saving updated cache").not()),
    );

    // No lock file is created and the pre-seeded cache is neither pruned nor rewritten.
    assert!(!lock_path.exists());
    assert_eq!(fs::read(cache_path.path()).unwrap(), before);
    assert_eq!(inos(&foo), inos(&bar));
}

#[test]
fn no_cache_globs_does_not_create_cache_dir_or_lock() {
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    foo.write_str(&lipsum(100)).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_parent = cache_dir.child("missing");
    let cache_path = cache_parent.child("digests");
    let lock_path = cache_path.path().with_extension("lock");

    hld!("--cache-path", cache_path, tmp.child("*.txt")).success();

    assert!(!cache_parent.path().exists());
    assert!(!lock_path.exists());
}

#[test]
fn clear_cache_without_cache_globs_preserves_existing_behaviour() {
    let tmp = assert_fs::TempDir::new().unwrap();
    // Two same-size files: with the size filter, a lone unique-size file
    // is never hashed, so a digest must be computed for the assertion below.
    let foo = tmp.child("foo.txt");
    foo.write_str(&lipsum(100)).unwrap();
    let bar = tmp.child("bar.txt");
    bar.write_str(&lipsum(100)).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    let lock_path = cache_path.path().with_extension("lock");

    let mut seeded: HashMap<PathBuf, blake3::Hash> = HashMap::new();
    seeded.insert(PathBuf::from("/nonexistent/stale"), blake3::hash(b"stale"));
    let output_file = fs::File::create(cache_path.path()).unwrap();
    bincode::serialize_into(&output_file, &seeded).unwrap();
    let before = fs::read(cache_path.path()).unwrap();
    assert!(!lock_path.exists());

    hld!(
        "--log-level",
        "debug",
        "--cache-path",
        cache_path,
        "--clear-cache",
        tmp.child("*.txt")
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains("debug: computing digest of")
            .and(contains("debug: reading cache").not())
            .and(contains("debug: saving updated cache").not()),
    );

    // Today's behaviour with --clear-cache and no cache globs: cache setup
    // still creates and locks the lock file, but the cache file is not rewritten.
    assert!(lock_path.exists());
    assert_eq!(fs::read(cache_path.path()).unwrap(), before);
}

#[test]
fn cache_globs_still_prune_and_update_cache() {
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    foo.write_str(&lipsum(100)).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    let lock_path = cache_path.path().with_extension("lock");

    let mut seeded: HashMap<PathBuf, blake3::Hash> = HashMap::new();
    seeded.insert(PathBuf::from("/nonexistent/stale"), blake3::hash(b"stale"));
    let output_file = fs::File::create(cache_path.path()).unwrap();
    bincode::serialize_into(&output_file, &seeded).unwrap();
    let before = fs::read(cache_path.path()).unwrap();

    hld!(
        "--log-level",
        "debug",
        "--cache",
        foo,
        "--cache-path",
        cache_path
    )
    .success()
    .stdout(is_empty())
    .stderr(contains("debug: reading cache").and(contains("debug: saving updated cache")));

    assert!(lock_path.exists());
    let after = fs::read(cache_path.path()).unwrap();
    assert_ne!(after, before);
    let updated: HashMap<PathBuf, blake3::Hash> = bincode::deserialize(&after).unwrap();
    assert!(!updated.contains_key(&PathBuf::from("/nonexistent/stale")));
    assert!(updated.contains_key(foo.path()));
}

#[test]
fn no_cache_globs_dry_run_preserves_cache_and_reports_same_count() {
    let lorem_ipsum = lipsum(100);
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    let lock_path = cache_path.path().with_extension("lock");

    let mut seeded: HashMap<PathBuf, blake3::Hash> = HashMap::new();
    seeded.insert(PathBuf::from("/nonexistent/stale"), blake3::hash(b"stale"));
    seeded.insert(
        foo.path().to_path_buf(),
        blake3::hash(lorem_ipsum.as_bytes()),
    );
    let output_file = fs::File::create(cache_path.path()).unwrap();
    bincode::serialize_into(&output_file, &seeded).unwrap();
    let before = fs::read(cache_path.path()).unwrap();
    assert!(!lock_path.exists());

    hld!(
        "--log-level",
        "debug",
        "--dry-run",
        "--cache-path",
        cache_path,
        tmp.child("*.txt")
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        ))
        .and(contains("debug: reading cache").not())
        .and(contains("debug: saving updated cache").not()),
    );

    assert!(!lock_path.exists());
    assert_eq!(fs::read(cache_path.path()).unwrap(), before);
    assert_ne!(inos(&foo), inos(&bar));
}

#[test]
fn no_cache_globs_skips_corrupt_cache_without_deserialising() {
    let tmp = assert_fs::TempDir::new().unwrap();
    // Two same-size files: with the size filter, a lone unique-size file
    // is never hashed, so a digest must be computed for the assertion below.
    let foo = tmp.child("foo.txt");
    foo.write_str(&lipsum(100)).unwrap();
    let bar = tmp.child("bar.txt");
    bar.write_str(&lipsum(100)).unwrap();

    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    let lock_path = cache_path.path().with_extension("lock");

    fs::write(cache_path.path(), b"not a valid bincode cache").unwrap();
    let before = fs::read(cache_path.path()).unwrap();
    assert!(!lock_path.exists());

    hld!(
        "--log-level",
        "debug",
        "--cache-path",
        cache_path,
        tmp.child("*.txt")
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains("debug: computing digest of")
            .and(contains("debug: reading cache").not())
            .and(contains("debug: saving updated cache").not()),
    );

    assert!(!lock_path.exists());
    assert_eq!(fs::read(cache_path.path()).unwrap(), before);
}

#[test]
fn recursive() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let subdir = tmp.child("hop").child("hop").child("hop");
    let foo = subdir.child("foo.txt");
    let bar = subdir.child("bar.txt");
    subdir.mkdir_all().unwrap();
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    assert_ne!(inos(&foo), inos(&bar));

    hld!("--recursive", tmp)
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        )));

    assert_eq!(inos(&foo), inos(&bar));
}

#[test]
fn symlinking() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    assert_ne!(inos(&foo), inos(&bar));
    foo.assert(is_symlink().not());
    bar.assert(is_symlink().not());

    hld!(tmp.child("*.txt"), "--strategy", "symlink")
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        )));

    assert_eq!(inos(&foo), inos(&bar));
    assert!(is_symlink().eval(foo.path()) ^ is_symlink().eval(bar.path()));
    assert_eq!(
        fs::read_link(foo.path()).unwrap_or(foo.path().to_path_buf()),
        fs::read_link(bar.path()).unwrap_or(bar.path().to_path_buf())
    );
}

#[test]
fn unique_sizes_are_not_hashed() {
    let _cache_dir = setup_cache_dir();
    let tmp = assert_fs::TempDir::new().unwrap();
    tmp.child("a.txt").write_str("x").unwrap();
    tmp.child("b.txt").write_str("yy").unwrap();
    tmp.child("c.txt").write_str("zzz").unwrap();
    tmp.child("d.txt").write_str("wwww").unwrap();

    hld!("--log-level", "debug", tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(
            contains("0 B saved in the deduplication of 0 files")
                .and(contains("computing digest").not()),
        );
}

#[test]
fn only_size_colliding_files_are_hashed() {
    let _cache_dir = setup_cache_dir();
    let tmp = assert_fs::TempDir::new().unwrap();
    let unique_small = tmp.child("a.txt");
    let dup1 = tmp.child("b.txt");
    let dup2 = tmp.child("c.txt");
    let unique_large = tmp.child("d.txt");
    unique_small.write_str("x").unwrap();
    dup1.write_str("duplicate content").unwrap();
    dup2.write_str("duplicate content").unwrap();
    unique_large
        .write_str("a much longer unique file content")
        .unwrap();

    hld!("--log-level", "debug", tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(
            contains(format!(
                "{} saved in the deduplication of 1 files",
                pretty_bytes::converter::convert("duplicate content".len() as f64)
            ))
            .and(contains(format!(
                "debug: computing digest of {}",
                dup1.path().display()
            )))
            .and(contains(format!(
                "debug: computing digest of {}",
                dup2.path().display()
            )))
            .and(
                contains(format!(
                    "debug: computing digest of {}",
                    unique_small.path().display()
                ))
                .not(),
            )
            .and(
                contains(format!(
                    "debug: computing digest of {}",
                    unique_large.path().display()
                ))
                .not(),
            ),
        );

    assert_eq!(inos(&dup1), inos(&dup2));
    assert_ne!(inos(&unique_small), inos(&dup1));
    assert_ne!(inos(&unique_large), inos(&dup1));
}

#[test]
fn same_size_different_content_is_not_deduplicated() {
    let _cache_dir = setup_cache_dir();
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str("aaaa").unwrap();
    bar.write_str("bbbb").unwrap();

    hld!("--log-level", "debug", tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(
            contains("0 B saved in the deduplication of 0 files")
                .and(contains(format!(
                    "debug: computing digest of {}",
                    foo.path().display()
                )))
                .and(contains(format!(
                    "debug: computing digest of {}",
                    bar.path().display()
                ))),
        );

    assert_ne!(inos(&foo), inos(&bar));
}

#[test]
fn hardlink_farm_is_hashed_once_per_inode() {
    let _cache_dir = setup_cache_dir();
    let tmp = assert_fs::TempDir::new().unwrap();
    let first = tmp.child("a.txt");
    let second = tmp.child("b.txt");
    let third = tmp.child("c.txt");
    let other = tmp.child("d.txt");
    first.write_str("farm content").unwrap();
    fs::hard_link(first.path(), second.path()).unwrap();
    fs::hard_link(first.path(), third.path()).unwrap();
    other.write_str("farm content").unwrap();

    assert_eq!(inos(&first), inos(&second));
    assert_eq!(inos(&first), inos(&third));
    assert_ne!(inos(&first), inos(&other));

    let output = hld!("--log-level", "debug", tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

    // One digest for the farm inode (its first path) and one for
    // the distinct duplicate inode; never for b.txt or c.txt.
    assert_eq!(stderr.matches("computing digest").count(), 2, "{stderr}");
    assert!(stderr.contains(&format!(
        "debug: computing digest of {}",
        first.path().display()
    )));
    assert!(stderr.contains(&format!(
        "debug: computing digest of {}",
        other.path().display()
    )));
    assert!(!stderr.contains(&format!(
        "debug: computing digest of {}",
        second.path().display()
    )));
    assert!(!stderr.contains(&format!(
        "debug: computing digest of {}",
        third.path().display()
    )));

    assert_eq!(inos(&first), inos(&other));
    assert_eq!(inos(&second), inos(&other));
    assert_eq!(inos(&third), inos(&other));
    assert!(stderr.contains(&format!(
        "debug: hardlinking {} and {}",
        first.path().display(),
        other.path().display()
    )));
}

#[test]
fn hardlink_farm_alone_is_not_hashed() {
    let _cache_dir = setup_cache_dir();
    let tmp = assert_fs::TempDir::new().unwrap();
    let first = tmp.child("a.txt");
    let second = tmp.child("b.txt");
    first.write_str("farm content").unwrap();
    fs::hard_link(first.path(), second.path()).unwrap();

    hld!("--log-level", "debug", tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(
            contains("0 B saved in the deduplication of 0 files")
                .and(contains("computing digest").not()),
        );

    assert_eq!(inos(&first), inos(&second));
}

#[test]
fn interleaved_hardlinks_preserve_chain_order() {
    let tmp = assert_fs::TempDir::new().unwrap();
    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    // A1 (cache-first), B1 and A2 all share a digest; A1 and A2 are
    // the same inode, B1 is a distinct inode. Chain order is
    // A1, B1, A2, so dup[0] must be A1 and the hardlinking log must
    // link A1-B1 before A1-A2 (not group-major A1-A2, A1-B1).
    let a1 = tmp.child("a.txt");
    let b1 = tmp.child("b.txt");
    let a2 = tmp.child("z.txt");
    a1.write_str("interleaved content").unwrap();
    b1.write_str("interleaved content").unwrap();
    fs::hard_link(a1.path(), a2.path()).unwrap();

    assert_eq!(inos(&a1), inos(&a2));
    assert_ne!(inos(&a1), inos(&b1));

    let output = hld!(
        "--log-level",
        "debug",
        "--cache",
        a1,
        "--cache-path",
        cache_path,
        b1,
        a2
    )
    .success()
    .stdout(is_empty())
    .get_output()
    .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

    let first_link = format!(
        "debug: hardlinking {} and {}",
        a1.path().display(),
        b1.path().display()
    );
    // A2 is already a hardlink to A1, so it logs as such rather
    // than being hardlinked again; its position still pins dup[2].
    let second_link = format!(
        "debug: {} and {} are already hardlinked",
        a1.path().display(),
        a2.path().display()
    );
    let first_pos = stderr
        .find(&first_link)
        .unwrap_or_else(|| panic!("expected {first_link:?} in stderr:\n{stderr}"));
    let second_pos = stderr
        .find(&second_link)
        .unwrap_or_else(|| panic!("expected {second_link:?} in stderr:\n{stderr}"));
    assert!(
        first_pos < second_pos,
        "dup order must be A1, B1, A2:\n{stderr}"
    );
    // The second hardlink of the farm inode is never hashed.
    assert!(!stderr.contains(&format!(
        "debug: computing digest of {}",
        a2.path().display()
    )));

    assert_eq!(inos(&a1), inos(&b1));
    assert_eq!(inos(&a1), inos(&a2));
}

#[test]
fn unique_size_cache_path_is_still_hashed() {
    let tmp = assert_fs::TempDir::new().unwrap();
    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    let foo = tmp.child("foo.txt");
    foo.write_str("unique cache content").unwrap();

    cache_path.assert(missing());

    // A lone -c path has a unique size, so the dedup pass skips it,
    // but update_cache must still hash it and warm the cache.
    hld!(
        "--log-level",
        "debug",
        "--cache",
        foo,
        "--cache-path",
        cache_path
    )
    .success()
    .stdout(is_empty())
    .stderr(
        contains(format!(
            "debug: computing digest of {}",
            foo.path().display()
        ))
        .and(contains("debug: saving updated cache"))
        .and(contains("0 B saved in the deduplication of 0 files")),
    );

    cache_path.assert(exists());
}

#[test]
fn cached_non_first_hardlink_serves_group_from_cache() {
    let tmp = assert_fs::TempDir::new().unwrap();
    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    let first = tmp.child("a.txt");
    let second = tmp.child("b.txt");
    let other = tmp.child("c.txt");
    first.write_str("cached farm content").unwrap();
    fs::hard_link(first.path(), second.path()).unwrap();
    other.write_str("cached farm content").unwrap();

    assert_eq!(inos(&first), inos(&second));
    assert_ne!(inos(&first), inos(&other));

    // Warm the cache from the non-first hardlink only.
    hld!(
        "--log-level",
        "debug",
        "--cache",
        second,
        "--cache-path",
        cache_path
    )
    .success()
    .stdout(is_empty())
    .stderr(contains(format!(
        "debug: computing digest of {}",
        second.path().display()
    )));

    let output = hld!(
        "--log-level",
        "debug",
        "--cache",
        second,
        "--cache-path",
        cache_path,
        first,
        other
    )
    .success()
    .stdout(is_empty())
    .get_output()
    .clone();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

    // The farm group is served from the cached digest of `second`:
    // neither hardlink is hashed again; only the distinct inode is.
    assert!(!stderr.contains(&format!(
        "debug: computing digest of {}",
        first.path().display()
    )));
    assert!(!stderr.contains(&format!(
        "debug: computing digest of {}",
        second.path().display()
    )));
    assert!(stderr.contains(&format!(
        "debug: computing digest of {}",
        other.path().display()
    )));
    assert_eq!(stderr.matches("computing digest").count(), 1, "{stderr}");

    assert_eq!(inos(&first), inos(&other));
    assert_eq!(inos(&second), inos(&other));
}

#[test]
fn cache_path_can_be_dup_first() {
    let lorem_ipsum = lipsum(100);
    let tmp = assert_fs::TempDir::new().unwrap();
    let cache_dir = assert_fs::TempDir::new().unwrap();
    let cache_path = cache_dir.child("digests");
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    assert_ne!(inos(&foo), inos(&bar));

    // Caches are chained before paths, so foo is dup[0] and bar is
    // hardlinked to it, even though bar is the only raw glob.
    hld!(
        "--log-level",
        "debug",
        "--cache",
        foo,
        "--cache-path",
        cache_path,
        bar
    )
    .success()
    .stdout(is_empty())
    .stderr(contains(format!(
        "debug: hardlinking {} and {}",
        foo.path().display(),
        bar.path().display()
    )));

    assert_eq!(inos(&foo), inos(&bar));
}

#[test]
fn unreadable_unique_size_file_is_skipped() {
    let _cache_dir = setup_cache_dir();
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    foo.write_str("unique unreadable content").unwrap();
    fs::set_permissions(foo.path(), Permissions::from_mode(0o000)).unwrap();

    // A single distinct inode owns this size, so the file is never
    // opened or hashed and the permission error does not surface.
    hld!("--log-level", "debug", tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(
            contains("0 B saved in the deduplication of 0 files")
                .and(contains("computing digest").not()),
        );
}

#[test]
fn no_saving_for_already_linked_files() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir: bar and baz are already hardlinks of foo
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    let baz = tmp.child("baz.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    fs::hard_link(foo.path(), bar.path()).unwrap();
    fs::hard_link(foo.path(), baz.path()).unwrap();

    assert_eq!(inos(&foo), inos(&bar));
    assert_eq!(inos(&foo), inos(&baz));

    hld!(tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(contains("0 B saved in the deduplication of 0 files"));

    assert_eq!(inos(&foo), inos(&bar));
    assert_eq!(inos(&foo), inos(&baz));
}

#[test]
fn re_run_reports_no_saving() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();

    assert_ne!(inos(&foo), inos(&bar));

    hld!(tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        )));

    assert_eq!(inos(&foo), inos(&bar));

    // the second run has nothing left to link
    hld!(tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(contains("0 B saved in the deduplication of 0 files"));

    assert_eq!(inos(&foo), inos(&bar));
}

#[test]
fn dryrun_reports_would_be_linked() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    let baz = tmp.child("baz.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    bar.write_str(&lorem_ipsum).unwrap();
    baz.write_str(&lorem_ipsum).unwrap();

    hld!(tmp.child("*.txt"), "--dry-run")
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 2 files",
            pretty_bytes::converter::convert(2.0 * lorem_ipsum.len() as f64)
        )));

    assert_ne!(inos(&foo), inos(&bar));
    assert_ne!(inos(&foo), inos(&baz));
    assert_ne!(inos(&bar), inos(&baz));
}

#[test]
fn dryrun_skips_already_linked() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir: bar is already a hardlink of foo, baz is not
    let tmp = assert_fs::TempDir::new().unwrap();
    let foo = tmp.child("foo.txt");
    let bar = tmp.child("bar.txt");
    let baz = tmp.child("baz.txt");
    foo.write_str(&lorem_ipsum).unwrap();
    fs::hard_link(foo.path(), bar.path()).unwrap();
    baz.write_str(&lorem_ipsum).unwrap();

    assert_eq!(inos(&foo), inos(&bar));
    assert_ne!(inos(&foo), inos(&baz));

    hld!(tmp.child("*.txt"), "--dry-run")
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        )));

    assert_eq!(inos(&foo), inos(&bar));
    assert_ne!(inos(&foo), inos(&baz));
}

#[test]
fn hardlink_run_keeps_source_attributes() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir. aaa sorts first, so it is the source of the link
    let tmp = assert_fs::TempDir::new().unwrap();
    let src = tmp.child("aaa.txt");
    let dup = tmp.child("zzz.txt");
    src.write_str(&lorem_ipsum).unwrap();
    dup.write_str(&lorem_ipsum).unwrap();

    fs::set_permissions(src.path(), Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(dup.path(), Permissions::from_mode(0o644)).unwrap();
    filetime::set_file_mtime(src.path(), FileTime::from_unix_time(1_600_000_000, 0)).unwrap();
    filetime::set_file_mtime(dup.path(), FileTime::from_unix_time(1_700_000_000, 0)).unwrap();

    hld!(tmp.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        )));

    assert_eq!(inos(&src), inos(&dup));

    // the source (dup[0]) is authoritative: its mtime and mode are untouched,
    // and the hardlink shares them
    let src_metadata = fs::metadata(src.path()).unwrap();
    let dup_metadata = fs::metadata(dup.path()).unwrap();
    assert_eq!(src_metadata.permissions().mode() & 0o7777, 0o600);
    assert_eq!(src_metadata.mtime(), 1_600_000_000);
    assert_eq!(dup_metadata.permissions().mode() & 0o7777, 0o600);
    assert_eq!(dup_metadata.mtime(), 1_600_000_000);
}

#[test]
fn symlink_run_restores_link_attributes() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir. aaa sorts first, so it is the source of the link
    let tmp = assert_fs::TempDir::new().unwrap();
    let src = tmp.child("aaa.txt");
    let dup = tmp.child("zzz.txt");
    src.write_str(&lorem_ipsum).unwrap();
    dup.write_str(&lorem_ipsum).unwrap();

    fs::set_permissions(src.path(), Permissions::from_mode(0o600)).unwrap();
    fs::set_permissions(dup.path(), Permissions::from_mode(0o644)).unwrap();
    filetime::set_file_mtime(src.path(), FileTime::from_unix_time(1_600_000_000, 0)).unwrap();
    filetime::set_file_mtime(dup.path(), FileTime::from_unix_time(1_700_000_000, 0)).unwrap();

    hld!(tmp.child("*.txt"), "--strategy", "symlink")
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        )));

    // zzz is a new inode: a symlink to aaa, and the symlink strategy keeps the
    // attribute restore, unlike the hardlink one
    let link_metadata = fs::symlink_metadata(dup.path()).unwrap();
    assert!(link_metadata.file_type().is_symlink());
    assert_ne!(link_metadata.ino(), fs::metadata(src.path()).unwrap().ino());

    // the timestamps of the replaced file are restored on the new inode
    // (set_symlink_file_times does not follow the link)
    assert_eq!(link_metadata.mtime(), 1_700_000_000);
    assert_eq!(fs::metadata(src.path()).unwrap().mtime(), 1_600_000_000);

    // its mode is restored too, through the link: fs::set_permissions follows
    // symlinks, so it is set on the target
    assert_eq!(
        fs::metadata(dup.path()).unwrap().permissions().mode() & 0o7777,
        0o644
    );
    assert_eq!(
        fs::metadata(src.path()).unwrap().permissions().mode() & 0o7777,
        0o644
    );

    assert_eq!(fs::read_to_string(dup.path()).unwrap(), lorem_ipsum);
}

#[test]
fn cross_device_duplicate_counts_zero() {
    let _cache_dir = setup_cache_dir();
    let lorem_ipsum = lipsum(100);
    // set up the test dir: two duplicates on the device of the temp dir
    let tmp = assert_fs::TempDir::new().unwrap();
    let local1 = tmp.child("a1.txt");
    let local2 = tmp.child("a2.txt");
    local1.write_str(&lorem_ipsum).unwrap();
    local2.write_str(&lorem_ipsum).unwrap();

    // runtime gate: a host or container with a single mount cannot provide a
    // second device. The gate is recorded, not silently skipped.
    let Some(secondary) = secondary_device_dir(tmp.path()) else {
        record_test_gate(
            "cross_device_duplicate_counts_zero",
            &format!(
                "no writable directory on another device than {} among {:?}",
                tmp.path().display(),
                SECONDARY_DEVICE_CANDIDATES,
            ),
        );
        return;
    };
    clear_test_gate("cross_device_duplicate_counts_zero");

    // two more duplicates on the other device
    let other = assert_fs::TempDir::new_in(&secondary).unwrap();
    let remote1 = other.child("b1.txt");
    let remote2 = other.child("b2.txt");
    remote1.write_str(&lorem_ipsum).unwrap();
    remote2.write_str(&lorem_ipsum).unwrap();

    assert_ne!(inos(&local1).0, inos(&remote1).0);

    // whichever duplicate is found first, exactly one other member of the group
    // shares its device. The members on the other device must account for
    // nothing: 1 file and one copy of its size, not 3 files and 3 copies
    hld!(tmp.child("*.txt"), other.child("*.txt"))
        .success()
        .stdout(is_empty())
        .stderr(contains(format!(
            "{} saved in the deduplication of 1 files",
            pretty_bytes::converter::convert(lorem_ipsum.len() as f64)
        )));

    // exactly one of the two same-device pairs was linked...
    assert_ne!(
        inos(&local1) == inos(&local2),
        inos(&remote1) == inos(&remote2)
    );
    // ... and no link crosses devices
    assert_ne!(inos(&local1), inos(&remote1));
    assert_ne!(inos(&local1), inos(&remote2));
    assert_ne!(inos(&local2), inos(&remote1));
    assert_ne!(inos(&local2), inos(&remote2));

    // all four files are still there, still regular files, with their content
    for file in [&local1, &local2, &remote1, &remote2] {
        assert!(fs::symlink_metadata(file.path())
            .unwrap()
            .file_type()
            .is_file());
        assert_eq!(fs::read_to_string(file.path()).unwrap(), lorem_ipsum);
    }
}
