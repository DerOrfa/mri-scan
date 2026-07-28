use slint::ModelExt;
use std::cell::Ref;
use crate::{ConfigDlg, PeerEntry, Scanner};
use dicom::dictionary_std::uids::STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_FIND;
use dicom::ul::FullAeAddr;
use dimse::association::SendPayload;
use dimse::client::{Client as Client, ClientAssociation};
use dimse::definitions::RequestCode;
use dimse::status::StatusOk;
use slint::{Model, SharedString, VecModel};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::rc::Rc;
use std::str::FromStr;
use std::sync::{Arc, LazyLock};
use async_compat::Compat;
use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinSet;
use crate::config::Config;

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
	pub async fn probe(scn: &Scanner) -> Result<bool,String>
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
	pub async fn check_scanners(scanners: Rc<VecModel<Scanner>>) {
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

pub fn setup(config_dlg: Rc<ConfigDlg>, conf: Ref<Config>){
	for (mut scanner,idx) in conf.scanners.0.iter().zip(0usize..){
		scanner.online = false;
		conf.scanners.0.set_row_data(idx,scanner);
	}
	let scanner_table = conf.scanners.0.clone().map(|s|
		PeerEntry{data:Rc::new(VecModel::from_iter([s.name,s.address,s.aet,s.calling_aet])).into(),online:s.online}
	);
	config_dlg.set_scanners(Rc::new(scanner_table).into());

	let m = conf.scanners.0.clone();
	config_dlg.on_edit_scanners(move|row,col,val|{
		let mut scanner = m.row_data(row as usize).expect("Invalid row in scanners table");
		match col {
			0 => scanner.name = val,
			1 => scanner.address = val,
			2 => scanner.aet = val,
			3 => scanner.calling_aet = val,
			_ => panic!("invalid col in scanner list")
		}
		m.set_row_data(row as usize, scanner.clone());
		let m = m.clone();
		slint::spawn_local(Compat::new(async move{
			match ScannerManager::probe(&scanner).await
			{
				Ok(online) => {
					scanner.online = online;
					m.set_row_data(row as usize, scanner);
				}
				Err(e) => println!("Probing Scanner {} failure: {e:?}",scanner.name)
			}
		})).unwrap();
	});
	let scanners= conf.scanners.0.clone();
	config_dlg.on_remove_scanner(move|row|drop(scanners.remove(row as usize)));

	let servers=conf.scanners.0.clone();
	config_dlg.on_add_scanner(move||servers.push(Scanner::default()));

	slint::spawn_local(Compat::new(ScannerManager::check_scanners(conf.scanners.0.clone()))).unwrap();
}
