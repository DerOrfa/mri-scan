// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

pub mod scanners;
mod servers;
mod study_list;
mod http;
mod print;
mod config;

use std::path::PathBuf;
use clap::builder::PossibleValue;
use clap::{Parser, ValueEnum};
use slint::Model;
use crate::print::setup_printers;
use tracing::Level;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
	let main_window = MainWindow::new()?;

	let config = config::Config::setup(&main_window);
	let studies = study_list::setup(&main_window,config.borrow())?;
	
	setup_printers(&main_window, &config.borrow(), studies.clone());

	main_window.run()?;

	let scale = main_window.window().scale_factor();
	let size = main_window.window().size().to_logical(scale);
	let mut conf = config.borrow_mut();
	conf.window_size = (size.width,size.height);
	conf.selected_printer = main_window.get_printer_list().row_data(main_window.get_selected_printer() as usize).unwrap_or_default().to_string();
	drop(conf);

	if let Err(e) = config.save(){
		println!("Failed to save config {}", e);
	}
	Ok(())
}
