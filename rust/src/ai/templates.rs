//! Modèle de projet NOVA embarqué dans le binaire (fichiers de `rust/templates/nova`).

pub const NOVA_FILES: &[(&str, &[u8])] = &[
    (".gitignore", include_bytes!("../../templates/nova/.gitignore")),
    ("README.md", include_bytes!("../../templates/nova/README.md")),
    ("activations.py", include_bytes!("../../templates/nova/activations.py")),
    ("data.py", include_bytes!("../../templates/nova/data.py")),
    ("data/phrases.csv", include_bytes!("../../templates/nova/data/phrases.csv")),
    ("data/points.csv", include_bytes!("../../templates/nova/data/points.csv")),
    ("data/xor.csv", include_bytes!("../../templates/nova/data/xor.csv")),
    ("docs/guide.md", include_bytes!("../../templates/nova/docs/guide.md")),
    ("main.py", include_bytes!("../../templates/nova/main.py")),
    ("network.py", include_bytes!("../../templates/nova/network.py")),
    ("neuron.py", include_bytes!("../../templates/nova/neuron.py")),
    ("requirements.txt", include_bytes!("../../templates/nova/requirements.txt")),
    ("test.py", include_bytes!("../../templates/nova/test.py")),
    ("text.py", include_bytes!("../../templates/nova/text.py")),
    ("train.py", include_bytes!("../../templates/nova/train.py")),
];
