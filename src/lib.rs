//! Qorvexa library surface shared by native platform adapters.
pub mod lexer;
pub mod parser;
pub mod ir;
pub mod interpreter;
pub mod vm;
pub mod form_validation;
pub mod reactive;
pub mod collection;
pub mod ui_library;
pub mod ui_dsl;
pub mod qx_text;
pub mod qx_ui;
pub mod qx_raster;
pub mod qx_native_ffi;
pub mod android_jni;

pub mod package;

pub mod stdlib;
pub mod config;
pub mod framework;
pub mod json;
pub mod data_model;
pub mod network;
pub mod ai;
pub mod realtime;
