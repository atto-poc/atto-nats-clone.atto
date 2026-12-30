use atto_nats_tcp_interop::{
    probe, probe_preface_ping, probe_slow_consumer_isolation, probe_two_clients,
};
use std::env;
use std::net::SocketAddr;
use std::process::ExitCode;

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args.len() > 2 {
        return Err(
            "usage: atto-nats-tcp-interop <ip:port> [--two-clients|--slow-consumer|--preface]"
                .into(),
        );
    }
    let address: SocketAddr = args[0]
        .parse()
        .map_err(|error| format!("invalid socket address: {error}"))?;
    if args.len() == 1 {
        probe(address)?;
        println!("NATS_SINGLE_CLIENT_WIRE_PROBE=PASS");
    } else if args[1] == "--preface" {
        probe_preface_ping(address)?;
        println!("ATTO_NATS_NATIVE_PREFACE_WIRE_PROBE=PASS");
    } else if args[1] == "--slow-consumer" {
        probe_slow_consumer_isolation(address)?;
        println!("NATS_SLOW_CONSUMER_ISOLATION_PROBE=PASS");
    } else if args[1] == "--two-clients" {
        probe_two_clients(address)?;
        println!("NATS_TWO_CLIENT_ROUTING_PROBE=PASS");
    } else {
        return Err("unknown test mode".into());
    }
    println!("SERVER_IDENTITY_NOT_VERIFIED_BY_THIS_CLIENT=true");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("NATS_TCP_INTEROP_FAILED: {error}");
            ExitCode::FAILURE
        }
    }
}
