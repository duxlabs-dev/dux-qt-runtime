use super::*;
use std::collections::BTreeMap;
class! {
    pub META "MediaMetaData":dux_engine::builtin::QT_OBJECT,mod meta{
        state: |_|Rc::new(Meta::default());
        methods{
            "isEmpty"=>|o,_|Ok(entries(o).borrow().is_empty().into());
            "keys"=>|o,_|Ok(Value::Array(Rc::new(entries(o).borrow().keys().copied().map(Value::from).collect())));
            "value"=>|o,a|Ok(entries(o).borrow().get(&key(a)).cloned().unwrap_or_default());
            "stringValue"=>|o,a|Ok(Value::str(entries(o).borrow().get(&key(a)).map(Value::text).unwrap_or_default()));
            "insert"=>|o,a|{entries(o).borrow_mut().insert(key(a),a.get(1).cloned().unwrap_or_default());Ok(Value::Undefined)};
            "remove"=>|o,a|{entries(o).borrow_mut().remove(&key(a));Ok(Value::Undefined)};
            "clear"=>|o,_|{entries(o).borrow_mut().clear();Ok(Value::Undefined)};
            "metaDataKeyToString"=>|_,a|Ok(Value::str(KEYS.get(key(a) as usize).copied().unwrap_or_default()));
        }
        enums{"Key"{Title=0,Author=1,Comment=2,Description=3,Genre=4,Date=5,Language=6,Publisher=7,Copyright=8,Url=9,Duration=10,MediaType=11,FileFormat=12,AudioBitRate=13,AudioCodec=14,VideoBitRate=15,VideoCodec=16,VideoFrameRate=17,AlbumTitle=18,AlbumArtist=19,ContributingArtist=20,TrackNumber=21,Composer=22,LeadPerformer=23,ThumbnailImage=24,CoverArtImage=25,Orientation=26,Resolution=27,HasHdrContent=28}}
    }
}
const KEYS: &[&str] = &[
    "Title",
    "Author",
    "Comment",
    "Description",
    "Genre",
    "Date",
    "Language",
    "Publisher",
    "Copyright",
    "Url",
    "Duration",
    "Media type",
    "File format",
    "Audio bit rate",
    "Audio codec",
    "Video bit rate",
    "Video codec",
    "Video frame rate",
    "Album title",
    "Album artist",
    "Contributing artist",
    "Track number",
    "Composer",
    "Lead performer",
    "Thumbnail image",
    "Cover art image",
    "Orientation",
    "Resolution",
    "Has HDR content",
];
#[derive(Default)]
struct Meta(RefCell<BTreeMap<i32, Value>>);
impl Native for Meta {}
fn entries(o: &Obj) -> &RefCell<BTreeMap<i32, Value>> {
    &o.state::<Meta>().unwrap().0
}
fn key(a: &[Value]) -> i32 {
    first(a).number() as i32
}
pub fn make(o: &Obj, duration: i64) -> Value {
    let obj = Obj::of(o.engine(), &META);
    if duration > 0 {
        entries(&obj).borrow_mut().insert(10, (duration as f64).into());
    }
    Value::Object(obj)
}
