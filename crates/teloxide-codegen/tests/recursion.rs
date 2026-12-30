use serde_json::json;
use teloxide_codegen::generate_types;

#[test]
fn mutual_recursion_boxes_only_the_reference_back_to_the_ancestor() {
    let schema = json!({"types":{
        "A":{"name":"A","fields":[{"name":"child","required":true,"types":["B"]}]},
        "B":{"name":"B","fields":[{"name":"parent","required":false,"types":["A"]}]},
        "C":{"name":"C","fields":[{"name":"other","required":false,"types":["A"]}]}
    }});
    let source = generate_types(&schema.to_string()).unwrap();
    assert!(source.contains("pub child: crate::types::B,"));
    assert!(source.contains("pub parent: Option<Box<crate::types::A>>,"));
    assert!(source.contains("pub other: Option<crate::types::A>,"));
}

#[test]
fn arrays_already_break_recursive_layouts() {
    let schema = json!({"types":{
        "A":{"name":"A","fields":[{"name":"children","required":true,"types":["Array of B"]}]},
        "B":{"name":"B","fields":[{"name":"parent","required":true,"types":["A"]}]}
    }});
    let source = generate_types(&schema.to_string()).unwrap();
    assert!(source.contains("pub children: Vec<crate::types::B>,"));
    assert!(source.contains("pub parent: crate::types::A,"));
}

#[test]
fn cycles_can_close_through_tagged_variants() {
    let schema = json!({"types":{
        "Branch":{"name":"Branch","fields":[
            {"name":"type","required":true,"types":["String"],"description":"Always \"branch\""},
            {"name":"next","required":false,"types":["Node"]}
        ]},
        "Node":{"name":"Node","subtypes":["Branch"]}
    }});
    let source = generate_types(&schema.to_string()).unwrap();
    assert!(source.contains("pub next: Option<crate::types::Node>,"));
    assert!(source.contains("Branch(Box<crate::types::Branch>)"));
    assert!(source.contains("Self::Branch(Box::new(value))"));
}
