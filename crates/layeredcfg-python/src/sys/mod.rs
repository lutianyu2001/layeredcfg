//! Text between the system and Python, as os.environ has it on each system, so that a value that is no valid text is
//! reported as an invalid value instead of failing to convert. Each system's module gives the same two functions: to
//! drop a system, delete its module and its two lines here.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(crate) use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::*;
