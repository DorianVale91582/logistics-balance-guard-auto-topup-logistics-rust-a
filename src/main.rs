use logistics_balance_guard::{InfraiClient, LogisticsService, ShipmentEvent};

fn main() {
    let client = match InfraiClient::from_env() {
        Ok(client) => client,
        Err(error) => { eprintln!("{error}"); return; }
    };
    let transport = client.clone();
    let service = LogisticsService::new(client, 10.0);
    let event = ShipmentEvent::Delivered { shipment_id: "S-2026-001".into(), proof_object: "pod/S-2026-001.pdf".into() };
    match logistics_balance_guard::block_on(service.process(12.0, event)) {
        Ok(requests) => {
            for request in &requests {
                match transport.send(request) {
                    Ok(body) => println!("{} {}: {}", request.method, request.path, body),
                    Err(error) => { eprintln!("{error}"); return; }
                }
            }
        }
        Err(error) => eprintln!("{error}"),
    }
}
