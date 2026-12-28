use super::*;
pub(crate) use crate::test_support::identity;

pub(crate) fn open(root: &Path) -> (Remote<Queue>, Queue) {
    let path = root.join("servers.json");
    let catalog = if path.exists() {
        serde_json::from_slice(&rovar_storage::fs::read(path).unwrap()).unwrap()
    } else {
        Catalog::default()
    };
    let mut remote = Remote::new(root, catalog);
    let mut cx = Queue::new(BTreeSet::new(), |_, _, _| unreachable!());
    remote.recover(&mut cx);
    (remote, cx)
}

pub(crate) fn drain(remote: &mut Remote<Queue>, cx: &mut Queue) {
    while !cx.jobs.is_empty() {
        for job in std::mem::take(&mut cx.jobs) {
            pollster::block_on(job)(remote, cx);
        }
    }
    assert!(!remote.is_busy());
}
