//! Native Rust Protobuf v3 Wire Definitions for TikTok LIVE Webcast.
//! Field tags match `tiktok-live-proto` v3 & `tiktok-schema.proto` verbatim.

use prost::Message;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Message)]
pub struct PushHeader {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(string, tag = "2")]
    pub value: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastPushFrame {
    #[prost(int64, tag = "1")]
    pub seq_id: i64,
    #[prost(int64, tag = "2")]
    pub log_id: i64,
    #[prost(int64, tag = "3")]
    pub service: i64,
    #[prost(int64, tag = "4")]
    pub method: i64,
    #[prost(message, repeated, tag = "5")]
    pub headers: Vec<PushHeader>,
    #[prost(string, tag = "6")]
    pub payload_encoding: String,
    #[prost(string, tag = "7")]
    pub payload_type: String,
    #[prost(bytes = "vec", tag = "8")]
    pub payload: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
pub struct BaseProtoMessage {
    #[prost(string, tag = "1")]
    pub method: String,
    #[prost(bytes = "vec", tag = "2")]
    pub payload: Vec<u8>,
    #[prost(int64, tag = "3")]
    pub msg_id: i64,
    #[prost(int32, tag = "4")]
    pub msg_type: i32,
    #[prost(int64, tag = "5")]
    pub offset: i64,
    #[prost(bool, tag = "6")]
    pub is_history: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoMessageFetchResult {
    #[prost(message, repeated, tag = "1")]
    pub messages: Vec<BaseProtoMessage>,
    #[prost(string, tag = "2")]
    pub cursor: String,
    #[prost(int64, tag = "3")]
    pub fetch_interval: i64,
    #[prost(int64, tag = "4")]
    pub now: i64,
    #[prost(string, tag = "5")]
    pub internal_ext: String,
    #[prost(int32, tag = "6")]
    pub fetch_type: i32,
    #[prost(map = "string, string", tag = "7")]
    pub ws_params: HashMap<String, String>,
    #[prost(int64, tag = "8")]
    pub heartbeat_duration: i64,
    #[prost(bool, tag = "9")]
    pub needs_ack: bool,
    #[prost(string, tag = "10")]
    pub ws_url: String,
    #[prost(bool, tag = "11")]
    pub is_first: bool,
    #[prost(string, tag = "12")]
    pub history_comment_cursor: String,
    #[prost(bool, tag = "13")]
    pub history_no_more: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct HeartbeatMessage {
    #[prost(uint64, tag = "1")]
    pub room_id: u64,
    #[prost(uint64, tag = "2")]
    pub send_packet_seq_id: u64,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastImEnterRoomMessage {
    #[prost(int64, tag = "1")]
    pub room_id: i64,
    #[prost(string, tag = "2")]
    pub room_tag: String,
    #[prost(string, tag = "3")]
    pub live_region: String,
    #[prost(int64, tag = "4")]
    pub live_id: i64,
    #[prost(string, tag = "5")]
    pub identity: String,
    #[prost(string, tag = "6")]
    pub cursor: String,
    #[prost(int64, tag = "7")]
    pub account_type: i64,
    #[prost(int64, tag = "8")]
    pub enter_unique_id: i64,
    #[prost(string, tag = "9")]
    pub filter_welcome_msg: String,
    #[prost(bool, tag = "10")]
    pub is_anchor_continue_keep_msg: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct Text {
    #[prost(string, tag = "1")]
    pub key: String,
    #[prost(string, tag = "2")]
    pub default_pattern: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct CommonMessageData {
    #[prost(string, tag = "1")]
    pub method: String,
    #[prost(int64, tag = "2")]
    pub msg_id: i64,
    #[prost(int64, tag = "3")]
    pub room_id: i64,
    #[prost(int64, tag = "4")]
    pub create_time: i64,
    #[prost(string, tag = "7")]
    pub describe: String,
    #[prost(message, optional, tag = "8")]
    pub display_text: Option<Text>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ImageModel {
    #[prost(string, repeated, tag = "1")]
    pub url_list: Vec<String>,
    #[prost(string, tag = "2")]
    pub uri: String,
    #[prost(int32, tag = "3")]
    pub height: i32,
    #[prost(int32, tag = "4")]
    pub width: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct User {
    #[prost(int64, tag = "1")]
    pub id: i64,
    #[prost(string, tag = "3")]
    pub nickname: String,
    #[prost(string, tag = "5")]
    pub bio_description: String,
    #[prost(message, optional, tag = "9")]
    pub avatar_thumb: Option<ImageModel>,
    #[prost(message, optional, tag = "10")]
    pub avatar_medium: Option<ImageModel>,
    #[prost(message, optional, tag = "11")]
    pub avatar_large: Option<ImageModel>,
    #[prost(bool, tag = "12")]
    pub verified: bool,
    #[prost(string, tag = "26")]
    pub special_id: String,
    #[prost(string, tag = "38")]
    pub display_id: String,
    #[prost(string, tag = "46")]
    pub sec_uid: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct Gift {
    #[prost(message, optional, tag = "1")]
    pub image: Option<ImageModel>,
    #[prost(string, tag = "2")]
    pub describe: String,
    #[prost(int32, tag = "4")]
    pub duration: i32,
    #[prost(int64, tag = "5")]
    pub id: i64,
    #[prost(bool, tag = "10")]
    pub combo: bool,
    #[prost(int32, tag = "11")]
    pub gift_type: i32,
    #[prost(int32, tag = "12")]
    pub diamond_count: i32,
    #[prost(string, tag = "16")]
    pub name: String,
    #[prost(message, optional, tag = "21")]
    pub icon: Option<ImageModel>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastChatMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<CommonMessageData>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<User>,
    #[prost(string, tag = "3")]
    pub content: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastBarrageMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<CommonMessageData>,
    #[prost(int32, tag = "3")]
    pub msg_type: i32,
    #[prost(message, optional, tag = "5")]
    pub content: Option<Text>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastGiftMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<CommonMessageData>,
    #[prost(int64, tag = "2")]
    pub gift_id: i64,
    #[prost(int32, tag = "4")]
    pub group_count: i32,
    #[prost(int32, tag = "5")]
    pub repeat_count: i32,
    #[prost(int32, tag = "6")]
    pub combo_count: i32,
    #[prost(message, optional, tag = "7")]
    pub user: Option<User>,
    #[prost(int32, tag = "9")]
    pub repeat_end: i32,
    #[prost(int64, tag = "11")]
    pub group_id: i64,
    #[prost(message, optional, tag = "15")]
    pub gift: Option<Gift>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastLikeMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<CommonMessageData>,
    #[prost(int32, tag = "2")]
    pub count: i32,
    #[prost(int64, tag = "3")]
    pub total: i64,
    #[prost(message, optional, tag = "5")]
    pub user: Option<User>,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastSocialMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<CommonMessageData>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<User>,
    #[prost(int64, tag = "3")]
    pub share_type: i64,
    #[prost(int64, tag = "4")]
    pub action: i64,
    #[prost(int64, tag = "6")]
    pub follow_count: i64,
    #[prost(int32, tag = "8")]
    pub share_count: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastMemberMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<CommonMessageData>,
    #[prost(message, optional, tag = "2")]
    pub user: Option<User>,
    #[prost(int32, tag = "3")]
    pub member_count: i32,
    #[prost(int32, tag = "10")]
    pub action: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastRoomUserSeqMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<CommonMessageData>,
    #[prost(int64, tag = "3")]
    pub total: i64,
    #[prost(int64, tag = "7")]
    pub total_user: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct WebcastControlMessage {
    #[prost(message, optional, tag = "1")]
    pub common: Option<CommonMessageData>,
    #[prost(int32, tag = "2")]
    pub action: i32,
    #[prost(string, tag = "3")]
    pub tips: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_push_frame_and_chat_message() {
        let user = User {
            id: 7392784893984211984,
            nickname: "Duong Birken".to_string(),
            bio_description: String::new(),
            avatar_thumb: Some(ImageModel {
                url_list: vec!["https://p16-sign-sg.tiktokcdn.com/avatar.jpeg".to_string()],
                uri: String::new(),
                height: 100,
                width: 100,
            }),
            avatar_medium: None,
            avatar_large: None,
            verified: true,
            special_id: String::new(),
            display_id: "duongbirken".to_string(),
            sec_uid: "MS4wLjABAAAAtest".to_string(),
        };
        let chat = WebcastChatMessage {
            common: None,
            user: Some(user),
            content: "Hello Rust Engine V2!".to_string(),
        };
        let mut chat_bytes = Vec::new();
        chat.encode(&mut chat_bytes).unwrap();

        let fetch = ProtoMessageFetchResult {
            messages: vec![BaseProtoMessage {
                method: "WebcastChatMessage".to_string(),
                payload: chat_bytes,
                msg_id: 42,
                msg_type: 1,
                offset: 0,
                is_history: false,
            }],
            cursor: "1760000000_cursor".to_string(),
            fetch_interval: 1000,
            now: 1760000000,
            internal_ext: "internal_ext_ack_test".to_string(),
            fetch_type: 0,
            ws_params: HashMap::new(),
            heartbeat_duration: 10,
            needs_ack: true,
            ws_url: "wss://webcast16-ws-sg.tiktok.com/webcast/im/push/v2/".to_string(),
            is_first: true,
            history_comment_cursor: String::new(),
            history_no_more: false,
        };
        let mut fetch_bytes = Vec::new();
        fetch.encode(&mut fetch_bytes).unwrap();

        let frame = WebcastPushFrame {
            seq_id: 1,
            log_id: 999,
            service: 0,
            method: 0,
            headers: vec![],
            payload_encoding: "pb".to_string(),
            payload_type: "msg".to_string(),
            payload: fetch_bytes,
        };
        let mut wire = Vec::new();
        frame.encode(&mut wire).unwrap();

        let decoded_frame = WebcastPushFrame::decode(wire.as_slice()).unwrap();
        assert_eq!(decoded_frame.log_id, 999);
        let decoded_fetch =
            ProtoMessageFetchResult::decode(decoded_frame.payload.as_slice()).unwrap();
        assert_eq!(decoded_fetch.messages.len(), 1);
        let decoded_chat =
            WebcastChatMessage::decode(decoded_fetch.messages[0].payload.as_slice()).unwrap();
        assert_eq!(decoded_chat.content, "Hello Rust Engine V2!");
        assert_eq!(decoded_chat.user.unwrap().display_id, "duongbirken");
    }
}
