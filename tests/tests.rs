#![allow(clippy::disallowed_names)]
mod common;

use crate::common::*;
use assert_cmd::prelude::*;
use assert_fs::prelude::*;
use lipsum::lipsum;
use predicates::prelude::predicate::path::*;
use predicates::prelude::predicate::str::*;
use predicates::prelude::*;
use std::fs;
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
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
        .stderr(contains("3 files"))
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
