use std::borrow::Borrow;
use std::cell::Ref;
use std::rc::Rc;
use printers::common::base::errors::PrintersError;
use printers::common::base::job::PrinterJobOptions;
use printers::common::base::printer::Printer;
use printers::common::converters::Converter;
use printers::get_printers;
use slint::{MapModel, Model, ToSharedString, VecModel};
use tracing::error;
use crate::config::Config;
use crate::MainWindow;
use crate::model_list::ModelList;
use crate::study_list::{Study, StudyState};

fn identify(s:&Study) -> String{
	let name = s.name.as_str();
	if let Some(time) = s.timestamp.map(|t|t.format("%y%m%d_%H%M%S").to_string()){
		format!("{name}_{time}")
	} else {name.to_string()}
}


pub fn print(studies:&VecModel<Study>, printer:&Printer) -> Result<u64, PrintersError> {
	let mut out = String::new();
	for s in studies.iter().filter(|s|matches!(s.state, StudyState::Ok)){
		let on_scanner = s.on_scanner.unwrap();
		let ident = identify(&s);
		let found_in = s.found_in.unwrap();
		out += format!("{ident} is complete on {found_in} ({on_scanner} images)\n").as_str();
	}
	printer.print(out.as_bytes(),PrinterJobOptions {
		name: Some("Löschliste"),
		raw_properties: &[],
		converter: Converter::None,
	})
}

pub fn setup_printers(main_window: &MainWindow, conf: &Ref<Config>, studies:ModelList<Study>){
	let printers = Rc::new(VecModel::from(get_printers()));
	let printer_names = Rc::new(MapModel::new(printers.clone(),|p|
		format!("{} ({})",p.system_name,p.location).to_shared_string()
	));
	if let Some(selected) = printer_names.iter().position(|p|p == conf.selected_printer) {
		main_window.set_selected_printer(selected as i32)
	}
	main_window.set_printer_list(printer_names.into());
	main_window.on_print(move|index|{
		let printer = printers.row_data(index as usize).expect("Invalid printer");
		if let Err(e) = print(studies.borrow(), &printer){
			error!("Printer Error: {e:?}");
		}
	});
}
