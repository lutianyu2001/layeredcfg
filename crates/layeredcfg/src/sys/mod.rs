//! What differs between the systems the crate runs on. Each system's module gives the same functions, and the rest of
//! the crate calls them alone, so that a system is dropped by deleting its module and its two lines here.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(crate) use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::*;
