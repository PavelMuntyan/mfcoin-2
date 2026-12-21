use solochain_template_runtime::AccountId;

#[derive(Debug, clap::Parser)]
pub struct Cli {
	#[command(subcommand)]
	pub subcommand: Option<Subcommand>,

	#[clap(flatten)]
	pub run: sc_cli::RunCmd,

	/// Participate in GRANDPA without authoring PoW blocks.
	#[arg(long)]
	pub disable_pow_mining: bool,

	/// Public account receiving PoW rewards. No private key is required on the node.
	#[arg(long)]
	pub pow_payout_account: Option<AccountId>,

	/// Number of local CPU mining threads. Zero disables local hashing but retains external PoW work.
	#[arg(long, default_value_t = 1)]
	pub pow_mining_threads: usize,

	/// Serve `mfc_powWork` / `mfc_submitPowSeal` even when the RPC server listens on a
	/// non-loopback address (L-05). A node whose RPC is only on localhost serves them anyway.
	#[arg(long)]
	pub enable_pow_rpc: bool,

	/// Override the number of 64 KiB pages allocated to the runtime.
	#[arg(long)]
	pub runtime_heap_pages: Option<u64>,
}

#[derive(Debug, clap::Subcommand)]
#[allow(clippy::large_enum_variant)]
pub enum Subcommand {
	/// Key management cli utilities
	#[command(subcommand)]
	Key(sc_cli::KeySubcommand),

	/// Build a chain specification.
	/// DEPRECATED: `build-spec` command will be removed after 1/04/2026. Use `export-chain-spec`
	/// command instead.
	#[deprecated(
		note = "build-spec command will be removed after 1/04/2026. Use export-chain-spec command instead"
	)]
	BuildSpec(sc_cli::BuildSpecCmd),

	/// Export the chain specification.
	ExportChainSpec(sc_cli::ExportChainSpecCmd),

	/// Validate blocks.
	CheckBlock(sc_cli::CheckBlockCmd),

	/// Export blocks.
	ExportBlocks(sc_cli::ExportBlocksCmd),

	/// Export the state of a given block into a chain spec.
	ExportState(sc_cli::ExportStateCmd),

	/// Import blocks.
	ImportBlocks(sc_cli::ImportBlocksCmd),

	/// Remove the whole chain.
	PurgeChain(sc_cli::PurgeChainCmd),

	/// Revert the chain to a previous state.
	Revert(sc_cli::RevertCmd),

	/// Sub-commands concerned with benchmarking.
	#[command(subcommand)]
	Benchmark(frame_benchmarking_cli::BenchmarkCmd),

	/// Db meta columns information.
	ChainInfo(sc_cli::ChainInfoCmd),
}
