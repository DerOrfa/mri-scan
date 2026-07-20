use crate::{Config, MainWindow, Scanner, ScannerSetup};
use async_compat::Compat;
use dicom::dictionary_std::uids::STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_FIND;
use dicom::ul::FullAeAddr;
use dimse::association::SendPayload;
use dimse::client::{Client as Client, ClientAssociation};
use dimse::definitions::RequestCode;
use dimse::status::StatusOk;
use slint::{ComponentHandle, Model, SharedString, VecModel};
use std::cell::Ref;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::rc::Rc;
use std::str::FromStr;
use std::sync::{Arc, LazyLock};
use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinSet;

static CONNECTIONS:LazyLock<ScannerManager> = LazyLock::new(||ScannerManager::default());

#[derive(Default)]
pub struct ScannerManager
{
	connections: Arc<RwLock<HashMap<SharedString,Arc<Mutex<ClientAssociation>>>>>,
}

impl ScannerManager
{
	pub async fn get(scn:&Scanner) -> Result<Arc<Mutex<ClientAssociation>>,String> {
		let client = CONNECTIONS.connections.read().await.get(&scn.address).cloned();
		if let Some(client)= client {
			Ok(client)
		} else {
			Self::connect(scn).await
		}
	}
	async fn connect(scn: &Scanner) -> Result<Arc<Mutex<ClientAssociation>>, String>
	{
		println!("Connecting to scanner {}", scn.name);
		let client = match SocketAddr::from_str(scn.address.as_str())
			.map(|addr|FullAeAddr::new(&scn.aet,addr))
		{
			Ok(addr) =>
				Client::new(addr.into(), Some(scn.calling_aet.as_str()), []).await
					.map_err(|e| e.to_string()),
			Err(e) => Err(e.to_string()),
		}?;
		let client = Arc::new(Mutex::new(client));
		CONNECTIONS.connections.write().await.insert(scn.address.clone(), client.clone());
		Ok(client)
	}
	async fn echo(scn: &Scanner) -> Result<bool,String>
	{
		let client = Self::get(scn).await?;
		let mut client = client.lock().await;
		let r = client.new_request(RequestCode::C_ECHO,STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_FIND,[])
			.map_err(|e| e.to_string())?;
		client.send_request(r).await.map_err(|e| e.to_string())?;
		match client.receive_response(RequestCode::C_ECHO).await.map_err(|e|e.to_string())?.status
		{
			Ok(StatusOk::Success(_)) => Ok(true),
			Ok(r) => {
				println!("Unexpected reply from {} to C-ECHO: {r}",client.peer_address());
				Ok(false)
			},
			Err(e) => {
				println!("Error reply from {} to C-ECHO: {e}",client.peer_address());
				Err(e.to_string())
			}
		}
	}
	async fn probe(scn: &Scanner) -> Result<bool,String>
	{
		match SocketAddr::from_str(scn.address.as_str())
			.map(|addr|FullAeAddr::new(&scn.aet,addr))
		{
			Ok(addr) =>
				Client::probe(addr.into(), Some(scn.calling_aet.as_str())).await
					.map(|_|true)
					.map_err(|e| e.to_string()),
			Err(e) => Err(e.to_string()),
		}
	}
	async fn check_scanners(scanners: Rc<VecModel<Scanner>>) {
		let mut set = JoinSet::new();
		for (scn,index) in scanners.iter().zip(0..){
			set.spawn(async move {
				(Self::probe(&scn).await,index)
			});
		}
		for (r,index) in set.join_all().await{
			let mut data = scanners.row_data(index).unwrap();
			data.online = r.unwrap_or_else(|e| {
				println!("Failed to connect scanner {}: {e}",data.name);
				false
			});
			scanners.set_row_data(index,data);
		}
	}
}


pub fn setup(main_window: &MainWindow, conf: Ref<Config>) -> Result<Rc<VecModel<Scanner>>, slint::PlatformError> {
	let scanner_setup = Rc::new(ScannerSetup::new()?);
	let scanner_list = conf.scanner.0.clone();

	let mdl = scanner_list.clone();
	let stp= scanner_setup.clone();
	scanner_setup.on_confirm(move|| {
		let mut scanner = stp.get_scanner();
		if let Some(pos) = mdl.iter().position(|s| s.id == scanner.id) {
			mdl.set_row_data(pos, scanner);
		} else {
			scanner.id = mdl.row_count() as i32;
			mdl.push(scanner);
		}
		slint::spawn_local(Compat::new(ScannerManager::check_scanners(mdl.clone()))).unwrap();
		stp.hide().unwrap()
	});
	let stp= scanner_setup.clone();
	scanner_setup.on_canceled(move || stp.hide().unwrap());

	main_window.set_scanners(scanner_list.clone().into());
	slint::spawn_local(Compat::new(ScannerManager::check_scanners(scanner_list.clone()))).unwrap();

	let mdl = scanner_list.clone();
	main_window.on_change_scanner(move|id| {
		if let Some(server) = mdl.iter().find(|s| s.id == id) {
			scanner_setup.set_scanner(server);
		} else {
			scanner_setup.set_scanner(Scanner{id,..Default::default()});
		}
		scanner_setup.show().unwrap()
	});
	Ok(scanner_list)
}