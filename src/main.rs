// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

use slint::Model;

use async_compat::Compat;
use tokio::task::JoinSet;

slint::include_modules!();

async fn check_servers(model: slint::ModelRc<Server>) {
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

	let model = slint::VecModel::from_slice(&[
		Server { name: "google".into(), url:"https://www.google.de".into(), online:false },
		Server { name: "heise".into(), url:"https://www.heise.de".into(), online:false },
	]);

	main_window.set_servers(model.clone());

	main_window.show()?;

	slint::spawn_local(Compat::new(check_servers(model.clone()))).unwrap();

	main_window.run()
}
