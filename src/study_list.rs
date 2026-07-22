use crate::http::lookup;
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
use printers::get_printers;
use regex::Regex;
use slint::{spawn_local, ComponentHandle, MapModel, Model, ModelExt, SharedString, StandardListViewItem, ToSharedString, VecModel};
use std::borrow::Borrow;
use std::cell::Ref;
use std::collections::HashSet;
use std::rc::Rc;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::Mutex;
use crate::print::print;

#[derive(Default,Debug,Clone)]
pub enum StudyState{
	#[default]
	Waiting,
	Lookup,
	NotFound,
	Collecting,
	ImagesMissing,
	Ok,
}
#[derive(Default, Debug,Clone)]
pub struct Study{
	id:String,
	pub(crate) state:StudyState,
	pub(crate) name: SharedString,
	pub(crate) timestamp: Option<NaiveDateTime>,
	pub(crate) on_scanner:Option<u32>,
	missing:Option<u32>,
	orphan:Option<u32>,
	pub(crate) found_in: Option<SharedString>
}

pub fn setup(main_window: &MainWindow, conf: Ref<Config>, scanners:Rc<VecModel<Scanner>>, servers:Rc<VecModel<Server>>) -> Result<Rc<VecModel<Study>>, slint::PlatformError> {

	let studies= Rc::new(VecModel::<Study>::default());
	let sorted_studies = studies.clone().sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
	let mapped_studies = Rc::new(MapModel::new(sorted_studies,|s|{
		let timestamp_str = s.timestamp.map(|ts|
		ts.format("%H:%M:%S %Y-%m-%d").to_shared_string())
			.unwrap_or_else(|| "<--unknown-->".to_shared_string());
		let state_str = match s.state {
			StudyState::Waiting => "⭕",
			StudyState::Lookup => "🔍",
			StudyState::NotFound => "❌",
			StudyState::Collecting => "⏳",
			StudyState::ImagesMissing => "❌",
			StudyState::Ok => "✅",
		};
		Rc::new(VecModel::from_iter([
			StandardListViewItem::from(state_str),
			StandardListViewItem::from(s.name.clone()),
			StandardListViewItem::from(timestamp_str),
			StandardListViewItem::from(s.on_scanner.map(|v| v.to_shared_string()).unwrap_or_default()),
			StandardListViewItem::from(s.missing.map(|v|v.to_shared_string()).unwrap_or_default()),
			StandardListViewItem::from(s.orphan.map(|v|v.to_shared_string()).unwrap_or_default()),
			StandardListViewItem::from(s.found_in.unwrap_or_default()),
	   ])).into()
	}));

	setup_printers(main_window,&conf,studies.clone());

	let scanner_names = Rc::new(MapModel::new(scanners,|s|s.name));
	main_window.set_scanner_list(scanner_names.into());
	main_window.set_selected_scanner(conf.selected_scanner);
	main_window.set_studies(mapped_studies.into());

	let main_window_clone = main_window.clone_strong();
	let studies_clone = studies.clone();
	let blacklist = conf.blacklist.0.clone();
	main_window.on_update_studies(move||{
		let scanners= main_window_clone.get_scanners();
		if scanners.row_count()>0{
			let index = main_window_clone.get_selected_scanner();
			if let Some(scanner) = scanners.row_data(index as usize){
				let update = update_studies(studies_clone.clone(), blacklist.clone(), scanner, servers.clone());
				spawn_local(Compat::new(update)).unwrap();
			} else { println!("Invalid scanner at {index}") }
		}
	});
	main_window.invoke_update_studies();
	Ok(studies)
}

fn setup_printers(main_window: &MainWindow, conf: &Ref<Config>, studies:Rc<VecModel<Study>>){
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
			println!("Printer Error: {e:?}");
		}
	});
}

fn insert(mut obj:InMemDicomObject, studies:&VecModel<Study>, blacklist:&Vec<Regex>) -> dimse::error::Result<Option<Study>>
{
	let name = String::take_opt(&mut obj, tags::PATIENT_NAME)?.unwrap_or(String::from("<--unknown-->")).to_shared_string();
	for black in blacklist{
		if black.is_match(&name){
			println!("Ignoring study {name} as it was balcklisted by {black}");
			return Ok(None)
		}
	}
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
	let id = String::take(&mut obj, tags::STUDY_INSTANCE_UID)?;
	let timestamp = match (date, time) {
		(Some(d), Some(t)) => Some(NaiveDateTime::new(d, t)),
		(Some(d), None) => Some(d.into()),
		_ => None
	};
	println!("Adding study {} to list",name);
	let study = Study {id,name, timestamp, ..Default::default() };
	studies.push(study.clone());
	Ok(Some(study))
}

pub async fn update_studies(studies: Rc<VecModel<Study>>, blacklist:Rc<VecModel<SharedString>>, scanner: Scanner, servers:Rc<VecModel<Server>>)
{
	// @todo should only run, if scanner is online
	println!("Updating studies on scanner {}", scanner.name);
	studies.clear();
	let blacklist:Vec<_> = blacklist.iter().filter_map(|s|{
		Regex::new(s.as_str()).map_err(|e|println!("Regex Error: {e} when parsing {s}")).ok()
	}).collect();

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
			match insert(p, &studies, &blacklist)
			{
				Ok(Some(study)) => {
					let client_clone=client.clone();
					let studies_clone=studies.clone();
					let servers_clone=servers.clone();
					spawn_local(Compat::new(async move {
						check_instances(client_clone, studies_clone, study.id.as_str(), servers_clone).await
					})).unwrap();
				}
				Ok(None) => {}
				Err(e) => println!("Error inserting into studies: {e}"),
			}
		} else { println!("{}",p.err().unwrap()) }
	}
}

fn get_study(study_id:&str,studies:&VecModel<Study>) -> Option<Study> {
	studies.iter().find(|s| s.id.as_str() == study_id)
}
fn set_study(study: Study,studies:Rc<VecModel<Study>>) -> Result<(), String> {
	if let Some(index)=studies.iter().position(|s| s.id.as_str() == study.id.as_str())
	{
		Ok(studies.set_row_data(index,study))
	} else { Err(format!("Study {} does not exist", study.id)) }
}
fn set_study_state(state: StudyState,id:&str,studies:Rc<VecModel<Study>>) -> Result<(), String> {
	if let Some(mut s) = get_study(id, &studies){
		s.state=state;
		set_study(s,studies)
	} else { Err(format!("Study {} does not exist", id)) }
}

async fn check_instances(client:Arc<Mutex<ClientAssociation>>, studies:Rc<VecModel<Study>>, study_id:&str, servers:Rc<VecModel<Server>>) -> Result<(),String>
{
	let mut client = client.lock().await;
	println!("Checking series for study {}", study_id);
	set_study_state(StudyState::Lookup,study_id,studies.clone())?;
	let mut study = get_study(study_id,studies.borrow()).ok_or(format!("Study {} not found", study_id))?;
	let peer = client.peer_address().clone();
	let mut sc_instances =client.find(RetrieveLevel::IMAGE, [
		InMemElement::new(tags::STUDY_INSTANCE_UID, VR::UI, study.id.as_str()),
		InMemElement::new(tags::SERIES_INSTANCE_UID, VR::UI, PrimitiveValue::Empty),
		InMemElement::new(tags::SOP_INSTANCE_UID, VR::UI, PrimitiveValue::Empty),
	]).await.map_err(|e| e.to_string())?;
	let servers = servers.iter().into_iter().collect::<Vec<_>>();
	let mut first = None;
	let mut on_scanner = HashSet::new();
	while let Some(o) = sc_instances.next().await{
		match o {
			Ok(o) => {
				if let Ok(uid) = String::get(&o, tags::SOP_INSTANCE_UID){
					*study.on_scanner.get_or_insert_default() += 1;
					set_study(study.clone(),studies.clone())?;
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
	if let Some((server,study_id)) = first.unwrap().await.map_err(|e| e.to_string())?
	{
		study.found_in = Some(server.name.clone());
		study.state = StudyState::Collecting;
		set_study(study.clone(),studies.clone())?;
		let check = server.check_images(study_id,on_scanner).await;
		study.missing = Some(check.1);
		study.orphan = Some(check.2);
		study.state = if check.1 > 0  {StudyState::ImagesMissing} else { StudyState::Ok };
		set_study(study.clone(),studies.clone())?;
	} else {
		set_study_state(StudyState::NotFound,study_id,studies.clone())?;
	}
	Ok(())
}