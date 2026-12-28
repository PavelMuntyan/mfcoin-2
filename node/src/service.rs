//! Service and ServiceFactory implementation. Specialized wrapper over substrate service.

use crate::pow::Sha256Algorithm;
use futures::FutureExt;
use sc_client_api::{Backend, BlockBackend};
use sc_consensus_grandpa::SharedVoterState;
use sc_service::{
	error::Error as ServiceError, ChainType, Configuration, TaskManager,
};
use sc_telemetry::{Telemetry, TelemetryWorker};
use sc_transaction_pool_api::OffchainTransactionPoolFactory;
use solochain_template_runtime::{self, apis::RuntimeApi, opaque::Block};
use sp_keyring::Sr25519Keyring;
use std::{
	sync::{
		atomic::{AtomicBool, Ordering},
		Arc,
	},
	time::Duration,
};

pub(crate) type FullClient = sc_service::TFullClient<
	Block,
	RuntimeApi,
	sc_executor::WasmExecutor<sp_io::SubstrateHostFunctions>,
>;
type FullBackend = sc_service::TFullBackend<Block>;
type FullSelectChain = sc_consensus::LongestChain<FullBackend, Block>;

fn grandpa_justification_period() -> u32 {
	std::env::var("MFCOIN_GRANDPA_JUSTIFICATION_PERIOD")
		.ok()
		.map(|value| {
			value
				.parse::<u32>()
				.ok()
				.filter(|period| *period > 0)
				.expect("MFCOIN_GRANDPA_JUSTIFICATION_PERIOD must be a positive integer")
		})
		.unwrap_or(512)
}

pub type Service = sc_service::PartialComponents<
	FullClient,
	FullBackend,
	FullSelectChain,
	sc_consensus::DefaultImportQueue<Block>,
	sc_transaction_pool::TransactionPoolHandle<Block, FullClient>,
	(
		sc_consensus_grandpa::GrandpaBlockImport<FullBackend, Block, FullClient, FullSelectChain>,
		sc_consensus_grandpa::LinkHalf<Block, FullClient, FullSelectChain>,
		Option<Telemetry>,
	),
>;

/// ASERT activation height for this chain (see `crate::pow::asert_activation`).
fn pow_asert_activation(client: &FullClient, chain_type: ChainType) -> Result<Option<u32>, ServiceError> {
	use sp_blockchain::HeaderBackend;
	let is_dev_chain = matches!(chain_type, ChainType::Development | ChainType::Local);
	crate::pow::asert_activation(client.info().genesis_hash, is_dev_chain).map_err(ServiceError::Other)
}

pub fn new_partial(config: &Configuration) -> Result<Service, ServiceError> {
	let telemetry = config
		.telemetry_endpoints
		.clone()
		.filter(|x| !x.is_empty())
		.map(|endpoints| -> Result<_, sc_telemetry::Error> {
			let worker = TelemetryWorker::new(16)?;
			let telemetry = worker.handle().new_telemetry(endpoints);
			Ok((worker, telemetry))
		})
		.transpose()?;

	let executor = sc_service::new_wasm_executor::<sp_io::SubstrateHostFunctions>(&config.executor);
	let (client, backend, keystore_container, task_manager) =
		sc_service::new_full_parts::<Block, RuntimeApi, _>(
			config,
			telemetry.as_ref().map(|(_, telemetry)| telemetry.handle()),
			executor,
		)?;
	let client = Arc::new(client);
	let asert_activation = pow_asert_activation(&client, config.chain_spec.chain_type())?;

	let telemetry = telemetry.map(|(worker, telemetry)| {
		task_manager
			.spawn_handle()
			.spawn("telemetry", None, worker.run());
		telemetry
	});

	let select_chain = sc_consensus::LongestChain::new(backend.clone());

	let transaction_pool = Arc::from(
		sc_transaction_pool::Builder::new(
			task_manager.spawn_essential_handle(),
			client.clone(),
			config.role.is_authority().into(),
		)
		.with_options(config.transaction_pool.clone())
		.with_prometheus(config.prometheus_registry())
		.build(),
	);

	let (grandpa_block_import, grandpa_link) = sc_consensus_grandpa::block_import(
		client.clone(),
		grandpa_justification_period(),
		&client,
		select_chain.clone(),
		telemetry.as_ref().map(|x| x.handle()),
	)?;

	// H-01: blocks go PoW check -> GRANDPA import -> client, so the node registers the
	// ScheduledChange/ForcedChange digests that pallet_grandpa deposits. Before this the
	// inner import was the client itself and the voter set could never change.
	let pow_block_import = sc_consensus_pow::PowBlockImport::new(
		grandpa_block_import.clone(),
		client.clone(),
		Sha256Algorithm::new(client.clone(), asert_activation),
		0,
		select_chain.clone(),
		move |_, ()| async move {
			let timestamp = sp_timestamp::InherentDataProvider::from_system_time();
			Ok((timestamp,))
		},
	);
	let import_queue = sc_consensus_pow::import_queue(
		Box::new(pow_block_import),
		Some(Box::new(grandpa_block_import.clone())),
		Sha256Algorithm::new(client.clone(), asert_activation),
		&task_manager.spawn_essential_handle(),
		config.prometheus_registry(),
	)?;

	Ok(sc_service::PartialComponents {
		client,
		backend,
		task_manager,
		import_queue,
		keystore_container,
		select_chain,
		transaction_pool,
		other: (grandpa_block_import, grandpa_link, telemetry),
	})
}

/// Builds a new service for a full client.
pub fn new_full<
	N: sc_network::NetworkBackend<Block, <Block as sp_runtime::traits::Block>::Hash>,
>(
	config: Configuration,
	disable_pow_mining: bool,
	pow_payout_account: Option<solochain_template_runtime::AccountId>,
	pow_mining_threads: usize,
	enable_pow_rpc: bool,
) -> Result<TaskManager, ServiceError> {
	let sc_service::PartialComponents {
		client,
		backend,
		mut task_manager,
		import_queue,
		keystore_container,
		select_chain,
		transaction_pool,
		other: (grandpa_block_import, grandpa_link, mut telemetry),
	} = new_partial(&config)?;

	let mut net_config = sc_network::config::FullNetworkConfiguration::<
		Block,
		<Block as sp_runtime::traits::Block>::Hash,
		N,
	>::new(&config.network, config.prometheus_registry().cloned());
	let metrics = N::register_notification_metrics(config.prometheus_registry());

	let peer_store_handle = net_config.peer_store_handle();
	let grandpa_protocol_name = sc_consensus_grandpa::protocol_standard_name(
		&client
			.block_hash(0)
			.ok()
			.flatten()
			.expect("Genesis block exists; qed"),
		&config.chain_spec,
	);
	let (grandpa_protocol_config, grandpa_notification_service) =
		sc_consensus_grandpa::grandpa_peers_set_config::<_, N>(
			grandpa_protocol_name.clone(),
			metrics.clone(),
			peer_store_handle,
		);
	net_config.add_notification_protocol(grandpa_protocol_config);

	let (network, system_rpc_tx, tx_handler_controller, sync_service) =
		sc_service::build_network(sc_service::BuildNetworkParams {
			config: &config,
			net_config,
			client: client.clone(),
			transaction_pool: transaction_pool.clone(),
			spawn_handle: task_manager.spawn_handle(),
			import_queue,
			block_announce_validator_builder: None,
			warp_sync_config: None,
			block_relay: None,
			metrics,
		})?;

	if config.offchain_worker.enabled {
		let offchain_workers =
			sc_offchain::OffchainWorkers::new(sc_offchain::OffchainWorkerOptions {
				runtime_api_provider: client.clone(),
				is_validator: config.role.is_authority(),
				keystore: Some(keystore_container.keystore()),
				offchain_db: backend.offchain_storage(),
				transaction_pool: Some(OffchainTransactionPoolFactory::new(
					transaction_pool.clone(),
				)),
				network_provider: Arc::new(network.clone()),
				enable_http_requests: true,
				custom_extensions: |_| vec![],
			})?;
		task_manager.spawn_handle().spawn(
			"offchain-workers-runner",
			"offchain-worker",
			offchain_workers
				.run(client.clone(), task_manager.spawn_handle())
				.boxed(),
		);
	}

	let chain_type = config.chain_spec.chain_type();
	let asert_activation = pow_asert_activation(&client, chain_type.clone())?;
	let role = config.role;
	let name = config.network.node_name.clone();
	let enable_grandpa = !config.disable_grandpa;
	let prometheus_registry = config.prometheus_registry().cloned();
	let pow_worker = Arc::new(std::sync::Mutex::new(None));
	// L-05: the external-mining RPC is served only on a loopback-only RPC server, or when
	// the operator asks for it with --enable-pow-rpc.
	let rpc_listen: Option<Vec<std::net::SocketAddr>> =
		config.rpc.addr.as_ref().map(|endpoints| endpoints.iter().map(|endpoint| endpoint.listen_addr).collect());
	let serve_pow_rpc = crate::pow::pow_rpc_allowed(enable_pow_rpc, rpc_listen.as_deref());
	if !serve_pow_rpc {
		eprintln!("mfc_powWork / mfc_submitPowSeal are off: RPC listens beyond localhost; use --enable-pow-rpc to serve them");
	}

	let rpc_extensions_builder = {
		let client = client.clone();
		let pool = transaction_pool.clone();
		let pow_worker = pow_worker.clone();

		Box::new(move |_| {
			let deps = crate::rpc::FullDeps {
				client: client.clone(),
				pool: pool.clone(),
				pow: serve_pow_rpc.then(|| crate::pow::PowRpc::new(pow_worker.clone(), client.clone())),
			};
			crate::rpc::create_full(deps).map_err(Into::into)
		})
	};

	let _rpc_handlers = sc_service::spawn_tasks(sc_service::SpawnTasksParams {
		network: Arc::new(network.clone()),
		client: client.clone(),
		keystore: keystore_container.keystore(),
		task_manager: &mut task_manager,
		transaction_pool: transaction_pool.clone(),
		rpc_builder: rpc_extensions_builder,
		backend,
		system_rpc_tx,
		tx_handler_controller,
		sync_service: sync_service.clone(),
		config,
		telemetry: telemetry.as_mut(),
		tracing_execute_block: None,
	})?;

	if role.is_authority() && !disable_pow_mining {
		let payout_account = match pow_payout_account {
			Some(account) => account,
			None if matches!(chain_type, ChainType::Development | ChainType::Local) => {
				Sr25519Keyring::Alice.to_account_id()
			}
			None => {
				return Err(ServiceError::Other(
					"--pow-payout-account is required for PoW mining on a live chain".into(),
				))
			}
		};
		let mut payout_digest = vec![0u8];
		payout_digest.extend_from_slice(payout_account.as_ref());

		let proposer_factory = sc_basic_authorship::ProposerFactory::new(
			task_manager.spawn_handle(),
			client.clone(),
			transaction_pool.clone(),
			prometheus_registry.as_ref(),
			telemetry.as_ref().map(|x| x.handle()),
		);

		let (worker, worker_task) = sc_consensus_pow::start_mining_worker(
			// H-01: locally mined blocks also pass through the GRANDPA import.
			Box::new(sc_consensus_pow::PowBlockImport::new(
				grandpa_block_import.clone(),
				client.clone(),
				Sha256Algorithm::new(client.clone(), asert_activation),
				0,
				select_chain.clone(),
				move |_, ()| async move {
					let timestamp = sp_timestamp::InherentDataProvider::from_system_time();
					Ok((timestamp,))
				},
			)),
			client.clone(),
			select_chain,
			Sha256Algorithm::new(client.clone(), asert_activation),
			proposer_factory,
			sync_service.clone(),
			sync_service.clone(),
			Some(payout_digest),
			move |_, ()| async move {
				let timestamp = sp_timestamp::InherentDataProvider::from_system_time();
				Ok((timestamp,))
			},
			Duration::from_secs(2),
			Duration::from_secs(1),
		);
		*pow_worker.lock().map_err(|_| ServiceError::Other("PoW worker lock is poisoned".into()))? =
			Some(worker.clone());

		task_manager.spawn_essential_handle().spawn_blocking(
			"pow-worker",
			Some("block-authoring"),
			worker_task,
		);
		let stop = Arc::new(AtomicBool::new(false));
		let mut mining_handles = Vec::new();
		for thread_index in 0..pow_mining_threads {
			let worker = worker.clone();
			let mining_stop = stop.clone();
			mining_handles.push(std::thread::spawn(move || {
				futures::executor::block_on(async move {
					let mut version = worker.version();
					let mut nonce = thread_index as u64;
					loop {
						if mining_stop.load(Ordering::Relaxed) {
							break;
						}
						let current_version = worker.version();
						if current_version != version {
							version = current_version;
							nonce = thread_index as u64;
							continue;
						}
						if let Some(metadata) = worker.metadata() {
							let seal = crate::pow::find_seal_with_stride(
								&metadata.pre_hash,
								metadata.difficulty,
								&mut nonce,
								pow_mining_threads as u64,
							);
							if worker.version() != version {
								version = worker.version();
								nonce = thread_index as u64;
								continue;
							}
							if let Some(seal) = seal {
								worker.submit(seal).await;
							}
						} else {
							futures_timer::Delay::new(Duration::from_millis(100)).await;
						}
					}
				});
			}));
		}
		let lifecycle = crate::pow::MiningLifecycle::new(stop, mining_handles);
		task_manager.spawn_essential_handle().spawn_blocking(
			"pow-lifecycle",
			Some("block-authoring"),
			async move {
				let _lifecycle = lifecycle;
				futures::future::pending::<()>().await
			},
		);
	}

	if enable_grandpa {
		// if the node isn't actively participating in consensus then it doesn't
		// need a keystore, regardless of which protocol we use below.
		let keystore = if role.is_authority() {
			Some(keystore_container.keystore())
		} else {
			None
		};

		let grandpa_config = sc_consensus_grandpa::Config {
			// FIXME #1578 make this available through chainspec
			gossip_duration: Duration::from_millis(333),
			justification_generation_period: grandpa_justification_period(),
			name: Some(name),
			observer_enabled: false,
			keystore,
			local_role: role,
			telemetry: telemetry.as_ref().map(|x| x.handle()),
			protocol_name: grandpa_protocol_name,
		};

		// start the full GRANDPA voter
		// NOTE: non-authorities could run the GRANDPA observer protocol, but at
		// this point the full voter should provide better guarantees of block
		// and vote data availability than the observer. The observer has not
		// been tested extensively yet and having most nodes in a network run it
		// could lead to finality stalls.
		let grandpa_config = sc_consensus_grandpa::GrandpaParams {
			config: grandpa_config,
			link: grandpa_link,
			network,
			sync: Arc::new(sync_service),
			notification_service: grandpa_notification_service,
			voting_rule: sc_consensus_grandpa::VotingRulesBuilder::default().build(),
			prometheus_registry,
			shared_voter_state: SharedVoterState::empty(),
			telemetry: telemetry.as_ref().map(|x| x.handle()),
			offchain_tx_pool_factory: OffchainTransactionPoolFactory::new(transaction_pool),
		};

		// the GRANDPA voter task is considered infallible, i.e.
		// if it fails we take down the service with it.
		task_manager.spawn_essential_handle().spawn_blocking(
			"grandpa-voter",
			None,
			sc_consensus_grandpa::run_grandpa_voter(grandpa_config)?,
		);
	}

	Ok(task_manager)
}
