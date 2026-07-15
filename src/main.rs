// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

pub mod scanners;

use std::rc::Rc;
use slint::{Model, VecModel};

use async_compat::Compat;
use tokio::task::JoinSet;

slint::include_modules!();

async fn check_servers(model: Rc<VecModel<Server>>) {
	let mut set = JoinSet::new();
	for (svr,index) in model.iter().zip(0..){
		set.spawn(async move {
			reqwest::get(svr.url.to_string()).await.map(|r|(r,index))
		});
	}
	for r in set.join_all().await{
		match r {
			Ok((r,index)) => {
				let mut data = model.row_data(index).unwrap();
				data.online=true;
				model.set_row_data(index,data);
			}
			Err(e) => {eprintln!("request error {}", e);}
		}
	}
}

fn main() -> Result<(), slint::PlatformError> {
	let main_window = MainWindow::new()?;
	let server_setup = Rc::new(ServerSetup::new()?);

	let model = Rc::new(slint::VecModel::from_iter([
		Server {id:1, name: "google".into(), url:"https://www.google.de".into(), online:false },
		Server {id:2, name: "heise".into(), url:"https://www.heise.de".into(), online:false },
	]));

	main_window.set_servers(model.clone().into());
	slint::spawn_local(Compat::new(check_servers(model.clone()))).unwrap();

	let srv=server_setup.clone();
	let mdl = model.clone();
	server_setup.on_ok_clicked(move|| {
		let server = srv.get_server();
		if let Some(pos) = mdl.iter().position(|s| s.id == server.id) {
			mdl.set_row_data(pos, server);
		} else {
			mdl.push(server);
		}
		slint::spawn_local(Compat::new(check_servers(mdl.clone()))).unwrap();
		srv.hide().unwrap()
	});

	let srv= server_setup.clone();
	server_setup.on_cancel_clicked(move || srv.hide().unwrap());

	main_window.on_change_server(move|id| {
		if let Some(server) = model.iter().find(|s| s.id == id) {
			server_setup.set_server(server);
		} else {
			server_setup.set_server(Server::default());
		}
		server_setup.show().unwrap()
	});

	main_window.run()
}
