// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

pub mod scanners;
mod servers;
mod study_list;

use std::cell::RefCell;
use std::ops::Deref;
use std::rc::Rc;
use appconfig::AppConfigManager;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use slint::{Model, VecModel};

slint::include_modules!();

#[derive(Default)]
struct ModelList<T>(Rc<VecModel<T>>);

#[derive(Deserialize, Serialize, Default)]
pub struct Config {
	servers: ModelList<Server>,
	scanner: ModelList<Scanner>,
	selected_scanner:i32
}

impl<'de,T> Deserialize<'de> for ModelList<T> where T:Deserialize<'de> {
	fn deserialize<D>(deserializer: D) -> Result<Self, D::Error> where D: Deserializer<'de>	{
		let v:Vec<T> = Deserialize::deserialize(deserializer)?;
		Ok(ModelList(Rc::new(VecModel::from_iter(v.into_iter()))))
	}
}
impl<T> Serialize for ModelList<T> where T: Serialize + Clone + 'static {
	fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error> where S: Serializer
	{
		self.0.deref().iter().collect::<Vec<T>>().serialize(serializer)
	}
}

fn main() -> Result<(), slint::PlatformError> {
	let main_window = MainWindow::new()?;
	let config = Rc::from(RefCell::from(Config::default()));

	let manager = AppConfigManager::new(
		config.clone(),
		env!("CARGO_CRATE_NAME"), // CRATE_BIN_NAME etc..,
		"cbs.mpg.de",
	);
	if let Err(e) = manager.load(){
		println!("Failed to load config {}", e);
	}

	let servers= servers::setup(&main_window, config.borrow())?;
	let scanner_names= scanners::setup(&main_window, config.borrow())?;
	let studies = study_list::setup(&main_window, config.borrow(), scanner_names.clone())?;

	main_window.run()?;
	if let Err(e) = manager.save(){
		println!("Failed to save config {}", e);
	}
	Ok(())
}
