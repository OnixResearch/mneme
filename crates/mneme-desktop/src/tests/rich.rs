#[test]
fn definition_marker_does_not_capture_backlink() {
    let source = "[^cite]: source text\n\nRead this [^cite].";
    let marker = "[^cite]";
    let offset = super::super::footnote_source_offset(source, marker).expect("reference marker");
    assert_eq!(&source[offset..offset + marker.len()], marker);
    assert_eq!(source[..offset].matches('\n').count(), 2);
}
