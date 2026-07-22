// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

pub mod scanners;
mod servers;
mod study_list;
mod http;
mod print;

use std::cell::RefCell;
use std::ops::Deref;
use std::rc::Rc;
use appconfig::AppConfigManager;
use printers::get_default_printer;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use slint::{LogicalSize, Model, SharedString, ToSharedString, VecModel};

slint::include_modules!();

#[derive(Default)]
struct ModelList<T>(Rc<VecModel<T>>);

#[derive(Deserialize, Serialize, Default)]
pub struct Config {
	servers: ModelList<Server>,
	scanner: ModelList<Scanner>,
	selected_scanner:i32,
	selected_printer:String,
	blacklist:ModelList<SharedString>,
	window_size: (f32,f32)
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
	let blacklist = ["warmup", "Siemens Service", "Service Patient"];
	let blacklist = ModelList(VecModel::from_iter(blacklist.into_iter().map(|s|s.to_shared_string())).into());
	let selected_printer = get_default_printer().map(|p|p.system_name).unwrap_or_default();
	dbg!(&selected_printer);
	let config = Rc::from(RefCell::from(
		Config{window_size:(500.,400.),blacklist,selected_printer,..Default::default()}
	));

	let manager = AppConfigManager::new(
		config.clone(),
		env!("CARGO_CRATE_NAME"), // CRATE_BIN_NAME etc..,
		"cbs.mpg.de",
	);
	if let Err(e) = manager.load(){
		println!("Failed to load config {}", e);
	}

	let servers= servers::setup(&main_window, config.borrow())?;
	let scanners= scanners::setup(&main_window, config.borrow())?;
	let studies = study_list::setup(&main_window, config.borrow(), scanners.clone(),servers.clone())?;

	let size = config.borrow_mut().window_size;
	main_window.window().set_size(LogicalSize{ width: size.0, height: size.1 });
	main_window.run()?;
	let scale = main_window.window().scale_factor();
	let size = main_window.window().size().to_logical(scale);
	let mut conf = config.borrow_mut();
	conf.window_size = (size.width,size.height);
	conf.selected_printer = main_window.get_printer_list().row_data(main_window.get_selected_printer() as usize).unwrap_or_default().to_string();
	drop(conf);

	if let Err(e) = manager.save(){
		println!("Failed to save config {}", e);
	}
	Ok(())
}
