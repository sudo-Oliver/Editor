//! Runs external document compilers and turns their output into diagnostics.

mod blg;
mod config;
mod engine;
mod explain;
mod fontmap;
mod frame;
mod packages;
mod parse;
mod preamble;
mod process;
mod runner;
mod slides;
mod tidy;
mod tools;

pub use config::{Config, Engine, Mode, Trigger, find_main, relative_path, tex_folders, write_main, write_mode, write_tex_folders};
pub mod notes;
pub mod slidev;
pub use frame::{FrameLines, FramePreview, NEEDS_FRAGILE, SLIDE_OVERFLOW, frame_at, frame_in, fragile_edit, frames_needing_fragile, is_beamer, is_deck, deck_mode, typst_reads_input};
pub use explain::{Explanation, explain};
pub use packages::{Fix, Loaded, PackageFinding, ProjectUsage, check, loaded};
pub use parse::{Diagnostic, Severity, parse_latex_log, parse_pandoc, parse_tectonic, parse_typst};
pub use process::{Group, detach, no_window, running as process_running, spawn as spawn_group};
pub use slides::{Aspect, Dialect, SlideEdit, dialect as slide_dialect, duplicate_slide, move_slide, new_slide, set_aspect, slide_lines};
pub use runner::{BuildEvent, BuildManager, BuildOutcome, BuildRequest, OUTPUT_DIRECTORY, Variant};
pub use tools::{
    MACTEX_ROOT, MACTEX_TEXBIN, add_directory, child_env, child_path, complete_mactex, complete_texlive_windows, find_tool, forget_found, mactex_bin_in, plain_path, pretend_fresh, remove_directory, set_cache_directories, tex_bin,
    texlive_bin_in,
};
