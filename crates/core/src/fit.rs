use super::Fit;

#[test]
fn cover_maps_to_panscan_one() {
    assert_eq!(Fit::Cover.mpv_args(), vec![("panscan", "1.0")]);
}

#[test]
fn contain_maps_to_panscan_zero() {
    assert_eq!(Fit::Contain.mpv_args(), vec![("panscan", "0")]);
}

#[test]
fn stretch_disables_keepaspect() {
    assert_eq!(Fit::Stretch.mpv_args(), vec![("keepaspect", "no")]);
}

#[test]
fn original_disables_scaling() {
    assert_eq!(Fit::Original.mpv_args(), vec![("video-unscaled", "yes")]);
}
