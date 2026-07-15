// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

pub mod scanners;
mod servers;

use slint::Model;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
	let main_window = MainWindow::new()?;


	servers::setup(&main_window)?;
	scanners::setup(&main_window)?;

	main_window.run()
}
