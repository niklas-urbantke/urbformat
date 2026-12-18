// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use urbformat_core::hash::{self, HashAlgorithm};
use urbformat_core::progress::CancelToken;

use crate::progress_bar::ProgressBar;

pub fn run(path: &Path, names: &[String]) -> super::Result {
    let algorithms: Vec<HashAlgorithm> = if names.is_empty() {
        HashAlgorithm::ALL.to_vec()
    } else {
        names.iter().map(|name| name.parse()).collect::<Result<_, _>>()?
    };
    let mut bar = ProgressBar::new("Hashing");
    let results = hash::hash_file(path, &algorithms, &CancelToken::new(), &mut |p| bar.update(p))?;
    bar.finish();
    for result in results {
        println!("{:<8} {}", result.algorithm.name(), result.hex);
    }
    Ok(())
}
