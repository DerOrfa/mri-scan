use crate::{Config, MainWindow, Scanner, Study};
use async_compat::Compat;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use dicom::core::{PrimitiveValue, VR};
use dicom::dictionary_std::tags;
use dicom::dump::dump_object;
use dicom::object::mem::InMemElement;
use dicom::object::InMemDicomObject;
use dimse::{RetrieveLevel, Taker};
use futures::StreamExt;
use slint::{ComponentHandle, Model, SharedString, ToSharedString, VecModel};
use std::cell::Ref;
use std::rc::Rc;
use std::str::FromStr;
use crate::scanners::{ScannerManager};

pub fn setup(main_window: &MainWindow, conf: Ref<Config>, scanner_names:Rc<VecModel<SharedString>>) -> Result<Rc<VecModel<Study>>, slint::PlatformError> {
	let studies= Rc::new(VecModel::<Study>::default());
	main_window.set_scanner_list(scanner_names.into());
	main_window.set_selected_scanner(conf.selected_scanner);
	main_window.set_studies(studies.clone().into());

	let main_window_clone = main_window.clone_strong();
	let studies_clone = studies.clone();
	main_window.on_study_update(move||{
		let index = main_window_clone.get_selected_scanner();
		if let Some(scanner) = main_window_clone.get_scanners().row_data(index as usize){
			let update = update_studies(studies_clone.clone(), scanner);
			slint::spawn_local(Compat::new(update)).unwrap();
		} else { println!("Invalid scanner at {index}") }
	});
	main_window.invoke_study_update();
	Ok(studies)
}

fn sorted_insert(mut obj:InMemDicomObject, studies:&VecModel<Study>) -> dimse::error::Result<()>
{
	let date = String::take_opt(&mut obj, tags::STUDY_DATE)?
		.and_then(|d| NaiveDate::from_ymd_opt(
			i32::from_str(&d[..4]).expect("Date should be a valid i32"),
			u32::from_str(&d[4..6]).expect("Date should be a valid u32"),
			u32::from_str(&d[6..8]).expect("Date should be a valid u32"),
		));
	let time = String::take_opt(&mut obj, tags::STUDY_TIME)?
		.and_then(|d| NaiveTime::from_hms_opt(
			u32::from_str(&d[..2]).expect("Date should be a valid u32"),
			u32::from_str(&d[2..4]).expect("Date should be a valid u32"),
			u32::from_str(&d[4..6]).expect("Date should be a valid u32"),
		));
	let name = String::take_opt(&mut obj, tags::PATIENT_NAME)?.unwrap_or(String::from("<--unknown-->")).to_shared_string();
	let id = String::take(&mut obj, tags::STUDY_INSTANCE_UID)?.to_shared_string();
	let timestamp = match (date, time) {
		(Some(d), Some(t)) => Some(NaiveDateTime::new(d, t)),
		(Some(d), None) => Some(d.into()),
		_ => None
	};
	let timestamp_str = timestamp.map(|ts|ts.format("%H:%M:%S %Y-%m-%d").to_shared_string())
		.unwrap_or_else(|| "<--unknown-->".to_shared_string());
	let row = if let Some(ts) = timestamp { // if we have a timestamp
		studies.iter().position(|s|{ // find the first existing study that is older
			if let Ok(other_ts) = NaiveDateTime::parse_from_str(s.timestamp.as_str(), "%H:%M:%S %Y-%m-%d")
			{ts < other_ts} else {false}
		})
	} else { None };
	let row = row.unwrap_or(studies.row_count());
	if row < studies.row_count() {
		println!("Inserting study {name} at {row}");
		studies.set_row_data(row,Study {id,name,timestamp:timestamp_str});
	} else {
		println!("Adding study {name} to list");
		studies.push(Study {id,name,timestamp:timestamp_str});
	}
	Ok(())
}

pub async fn update_studies(studies: Rc<VecModel<Study>>, scanner: Scanner)
{
	println!("Updating studies on scanner {}", scanner.name);
	let client = match ScannerManager::get(&scanner).await{
		Ok(client) => client,
		Err(e) => {
			println!("Failed to connect to {}:{e}", scanner.name);
			return;
		}
	};
	let mut client = client.lock().await;
	let ident = [
		InMemElement::new(tags::PATIENT_NAME, VR::PN, PrimitiveValue::Empty),
		InMemElement::new(tags::STUDY_INSTANCE_UID, VR::UI, PrimitiveValue::Empty),
		InMemElement::new(tags::STUDY_DATE, VR::DA, PrimitiveValue::Empty),
		InMemElement::new(tags::STUDY_TIME, VR::TM, PrimitiveValue::Empty),
	];
	let mut pending = match client.find(RetrieveLevel::STUDY, ident).await
	{
		Ok(found) => found,
		Err(e) => {println!("Error looking up studies on scanner {}:{e}", scanner.name); return;}
	};

	while let Some(p) = pending.next().await{
		if let Ok(p)=p
		{
			dump_object(&p).unwrap();
			sorted_insert(p,&studies)
				.map_err(|e| println!("Error inserting into studies: {e}")).ok();
		} else { println!("e") }
	}
}