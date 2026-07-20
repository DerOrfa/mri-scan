use crate::scanners::ScannerManager;
use crate::{Config, MainWindow, Scanner, Server};
use async_compat::Compat;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use dicom::core::{PrimitiveValue, VR};
use dicom::dictionary_std::tags;
use dicom::object::mem::InMemElement;
use dicom::object::InMemDicomObject;
use dimse::client::ClientAssociation;
use dimse::{RetrieveLevel, Taker};
use futures::StreamExt;
use slint::{spawn_local, ComponentHandle, MapModel, Model, SharedString, StandardListViewItem, ToSharedString, VecModel};
use std::cell::Ref;
use std::collections::HashSet;
use std::rc::Rc;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::Mutex;
use crate::http::lookup;

#[derive(Default, Debug,Clone)]
pub struct Study{
	name: SharedString,
	id:String,
	timestamp: Option<NaiveDateTime>,
	on_scanner:Option<u32>,
	missing:Option<u32>,
	orphan:Option<u32>,
	found_in: Option<SharedString>
}

pub fn setup(main_window: &MainWindow, conf: Ref<Config>, scanners:Rc<VecModel<Scanner>>, servers:Rc<VecModel<Server>>) -> Result<Rc<VecModel<Study>>, slint::PlatformError> {
	let studies= Rc::new(VecModel::<Study>::default());
	let mapped_studies = Rc::new(MapModel::new(studies.clone(),|s|{
		let timestamp_str = s.timestamp.map(|ts|ts.format("%H:%M:%S %Y-%m-%d").to_shared_string())
			.unwrap_or_else(|| "<--unknown-->".to_shared_string());
		Rc::new(VecModel::from_iter([
			StandardListViewItem::from(s.name.clone()),
			StandardListViewItem::from(timestamp_str),
			StandardListViewItem::from(s.on_scanner.map(|v| v.to_shared_string()).unwrap_or_default()),
			StandardListViewItem::from(s.missing.map(|v|v.to_shared_string()).unwrap_or_default()),
			StandardListViewItem::from(s.orphan.map(|v|v.to_shared_string()).unwrap_or_default()),
			StandardListViewItem::from(s.found_in.unwrap_or_default()),
	   ])).into()
	}));
	let scanner_names = Rc::new(MapModel::new(scanners,|s|s.name));
	main_window.set_scanner_list(scanner_names.into());
	main_window.set_selected_scanner(conf.selected_scanner);
	main_window.set_studies(mapped_studies.into());

	let main_window_clone = main_window.clone_strong();
	let studies_clone = studies.clone();
	main_window.on_study_update(move||{
		let scanners= main_window_clone.get_scanners();
		if scanners.row_count()>0{
			let index = main_window_clone.get_selected_scanner();
			if let Some(scanner) = scanners.row_data(index as usize){
				let update = update_studies(studies_clone.clone(), scanner, servers.clone());
				spawn_local(Compat::new(update)).unwrap();
			} else { println!("Invalid scanner at {index}") }
		}
	});
	main_window.invoke_study_update();
	Ok(studies)
}

fn sorted_insert(mut obj:InMemDicomObject, studies:&VecModel<Study>) -> dimse::error::Result<usize>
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
	let id = String::take(&mut obj, tags::STUDY_INSTANCE_UID)?;
	let timestamp = match (date, time) {
		(Some(d), Some(t)) => Some(NaiveDateTime::new(d, t)),
		(Some(d), None) => Some(d.into()),
		_ => None
	};
	let row = if let Some(ts) = timestamp { // if we have a timestamp
		studies.iter().position(|s|{ // find the first existing study that is older
			if let Some(other_ts) = s.timestamp
			{ts > other_ts} else {false}
		})
	} else { None };
	let row = row.unwrap_or(studies.row_count());
	let study = Study {id,name, timestamp, ..Default::default() };
	if row < studies.row_count() {
		println!("Inserting study {} at {row}", study.name);
		studies.set_row_data(row,study);
	} else {
		println!("Adding study {} to list",study.name);
		studies.push(study);
	}
	Ok(row)
}

pub async fn update_studies(studies: Rc<VecModel<Study>>, scanner: Scanner, servers:Rc<VecModel<Server>>)
{
	// @todo should only run, if scanner is online
	println!("Updating studies on scanner {}", scanner.name);
	studies.clear();
	let client = match ScannerManager::get(&scanner).await{
		Ok(client) => client,
		Err(e) => {
			println!("Failed to connect to {}:{e}", scanner.name);
			return;
		}
	};
	let mut client_lock = client.lock().await;
	let ident = [
		InMemElement::new(tags::PATIENT_NAME, VR::PN, PrimitiveValue::Empty),
		InMemElement::new(tags::STUDY_INSTANCE_UID, VR::UI, PrimitiveValue::Empty),
		InMemElement::new(tags::STUDY_DATE, VR::DA, PrimitiveValue::Empty),
		InMemElement::new(tags::STUDY_TIME, VR::TM, PrimitiveValue::Empty),
	];
	let mut pending = match client_lock.find(RetrieveLevel::STUDY, ident).await
	{
		Ok(found) => found,
		Err(e) => {println!("Error looking up studies on scanner {}:{e}", scanner.name); return;}
	};

	while let Some(p) = pending.next().await{
		if let Ok(p)=p
		{
			match sorted_insert(p,&studies)
			{
				Ok(row) => {
					let client_clone=client.clone();
					let studies_clone=studies.clone();
					let servers_clone=servers.clone();
					spawn_local(Compat::new(async move {
						check_instances(client_clone, studies_clone, row, servers_clone).await
					})).unwrap();
				}
				Err(e) => println!("Error inserting into studies: {e}"),
			}
		} else { println!("{}",p.err().unwrap()) }
	}
}

async fn check_instances(client:Arc<Mutex<ClientAssociation>>, studies:Rc<VecModel<Study>>, index:usize, servers:Rc<VecModel<Server>>) -> dimse::error::Result<()>
{
	println!("Checking series on index {}", index);
	let mut client = client.lock().await;
	let mut study = studies.row_data(index).unwrap();
	let peer = client.peer_address().clone();
	let mut sc_instances =client.find(RetrieveLevel::IMAGE, [
		InMemElement::new(tags::STUDY_INSTANCE_UID, VR::UI, study.id.as_str()),
		InMemElement::new(tags::SOP_INSTANCE_UID, VR::UI, PrimitiveValue::Empty),
	]).await?;
	let servers = servers.iter().into_iter().collect::<Vec<_>>();
	let mut first = None;
	let mut on_scanner = HashSet::new();
	while let Some(o) = sc_instances.next().await{
		match o {
			Ok(o) => {
				if let Ok(uid) = String::get(&o, tags::SOP_INSTANCE_UID){
					*study.on_scanner.get_or_insert_default() += 1;
					studies.set_row_data(index,study.clone());
					on_scanner.insert(uid.clone());
					if first.is_none(){
						first = Some(tokio::spawn(lookup(uid,"instances",servers.clone())));
					}
				} else { println!("Invalid instance from {peer}") }
			}
			Err(e) => {println!("{e}")}
		}
	}
	drop(sc_instances);
	drop(client);
	if let Some((server,study_id)) = first.unwrap().await?
	{
		study.found_in = Some(server.name.clone());
		studies.set_row_data(index,study.clone());
		let check = server.check_images(study_id,on_scanner).await;
		study.missing = Some(check.1);
		study.orphan = Some(check.2);
		studies.set_row_data(index,study);
	}
	Ok(())
}