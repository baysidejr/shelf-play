//! Only our own system shows one window at a time. Elsewhere the desktop has its own ways.

use std::io::{self, ErrorKind};

pub fn show_again(_: &str) -> io::Result<bool> {
    Err(ErrorKind::Unsupported.into())
}

pub fn behind(_: &str) -> io::Result<Option<String>> {
    Err(ErrorKind::Unsupported.into())
}

pub fn show_behind(_: &str) -> io::Result<bool> {
    Err(ErrorKind::Unsupported.into())
}

pub fn close_behind(_: &str) -> io::Result<bool> {
    Err(ErrorKind::Unsupported.into())
}

pub fn is_in_front(_: &str) -> io::Result<bool> {
    Err(ErrorKind::Unsupported.into())
}
