use printers::common::base::errors::PrintersError;
use printers::common::base::job::PrinterJobOptions;
use printers::common::base::printer::Printer;
use printers::common::converters::{Converter, GhostscriptConverterOptions};
use slint::{Model, VecModel};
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
