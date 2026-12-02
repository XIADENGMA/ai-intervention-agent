//! The message tables. Each table is `(key, text)` in the order of `i18n.py`.
//!
//! A text may hold `{name}` placeholders. [`super::get_locale_message`] fills them.

const EN: &[(&str, &str)] = &[
    ("feedback.submitted", "Reply sent"),
    (
        "feedback.bodyMustBeJson",
        "Request body must be valid JSON, sent with Content-Type: application/json",
    ),
    (
        "feedback.bodyMustBeObject",
        "Request body must be a JSON object, not an array or a single value",
    ),
    (
        "feedback.bodyMustBeForm",
        "No answer in the request: send a form (multipart/form-data or application/x-www-form-urlencoded) with feedback_text and/or selected_options, or image files in fields named image_0, image_1, ...",
    ),
    (
        "feedback.payloadTooLarge",
        "Request is larger than the server accepts (limit: {limit})",
    ),
    (
        "feedback.requestLimitsExceeded",
        "Request exceeds a server limit (total {limit}, {field_limit} per text field, {parts} form parts)",
    ),
    (
        "feedback.alreadyAnswered",
        "This question was already answered. Your reply was not sent.",
    ),
    ("feedback.missingPrompt", "Missing field: prompt"),
    (
        "feedback.promptMustBeString",
        "Field prompt must be a string",
    ),
    (
        "feedback.optionsMustBeArray",
        "Field predefined_options must be an array",
    ),
    (
        "feedback.timeoutMustBeInt",
        "Field auto_resubmit_timeout must be an integer (seconds)",
    ),
    ("feedback.contentUpdated", "Content updated"),
    ("feedback.serverError", "Internal server error"),
    ("server.shuttingDown", "Server is shutting down"),
    ("notify.testSuccess", "Test push sent. Look at your iPhone."),
    ("notify.deviceKeyEmpty", "Device Key cannot be empty"),
    (
        "notify.sendFailedDetail",
        "Could not send the Bark push: {detail}",
    ),
    (
        "notify.sendFailedConfig",
        "Could not send the Bark push. Check your Bark settings.",
    ),
    (
        "notify.systemUnavailable",
        "Notification system unavailable",
    ),
    ("notify.testFailed", "Test failed"),
    ("notify.countZero", "count=0, ignored"),
    (
        "notify.systemDegraded",
        "Notification system unavailable, degraded",
    ),
    (
        "notify.globalOff",
        "Notification master switch is off, ignored",
    ),
    ("notify.barkDisabled", "Bark is disabled, ignored"),
    ("notify.barkKeyEmpty", "bark_device_key is empty, ignored"),
    (
        "notify.notTriggered",
        "Notification not triggered (may be disabled)",
    ),
    ("notify.triggerFailed", "Trigger failed"),
    ("notify.configUpdated", "Notification config updated"),
    (
        "notify.noUpdateFields",
        "No notification config fields to update were found in the request",
    ),
    ("notify.configUnavailable", "Config system unavailable"),
    ("notify.updateFailed", "Update failed"),
    ("notify.invalidFieldValue", "Invalid value for: {fields}"),
    ("notify.getFailed", "Failed to get config"),
    ("notify.newRequestTitle", "New question from your AI"),
    ("notify.barkTestTitle", "AI Intervention Agent test"),
    (
        "notify.barkTestBody",
        "This is a test push. If you can read it, Bark works.",
    ),
];

const ZH_CN: &[(&str, &str)] = &[
    ("feedback.submitted", "回复已发送"),
    (
        "feedback.bodyMustBeJson",
        "请求体必须是合法的 JSON，并带上 Content-Type: application/json",
    ),
    (
        "feedback.bodyMustBeObject",
        "请求体必须是 JSON 对象，不能是数组或单个值",
    ),
    (
        "feedback.bodyMustBeForm",
        "请求里没有答案：请发送表单（multipart/form-data 或 application/x-www-form-urlencoded），带 feedback_text 和/或 selected_options，或放在 image_0、image_1 等字段里的图片文件",
    ),
    (
        "feedback.payloadTooLarge",
        "请求体超过服务器允许的上限（{limit}）",
    ),
    (
        "feedback.requestLimitsExceeded",
        "请求超出服务器限制（总计 {limit}，每个文本字段 {field_limit}，最多 {parts} 个表单字段）",
    ),
    (
        "feedback.alreadyAnswered",
        "这条提问已经回复过了，这次的回复没有发送",
    ),
    ("feedback.missingPrompt", "缺少字段：prompt"),
    ("feedback.promptMustBeString", "字段 prompt 必须是字符串"),
    (
        "feedback.optionsMustBeArray",
        "字段 predefined_options 必须是数组",
    ),
    (
        "feedback.timeoutMustBeInt",
        "字段 auto_resubmit_timeout 必须是整数（秒）",
    ),
    ("feedback.contentUpdated", "内容已更新"),
    ("feedback.serverError", "服务器内部错误"),
    ("server.shuttingDown", "服务即将关闭"),
    ("notify.testSuccess", "测试推送已发送，请在 iPhone 上查看"),
    ("notify.deviceKeyEmpty", "Device Key 不能为空"),
    ("notify.sendFailedDetail", "Bark 推送发送失败：{detail}"),
    (
        "notify.sendFailedConfig",
        "Bark 推送发送失败，请检查 Bark 设置",
    ),
    ("notify.systemUnavailable", "通知系统不可用"),
    ("notify.testFailed", "测试失败"),
    ("notify.countZero", "count=0，已忽略"),
    ("notify.systemDegraded", "通知系统不可用，已降级"),
    ("notify.globalOff", "通知总开关未开启，已忽略"),
    ("notify.barkDisabled", "Bark 未启用，已忽略"),
    ("notify.barkKeyEmpty", "bark_device_key 为空，已忽略"),
    ("notify.notTriggered", "通知未触发（可能已禁用）"),
    ("notify.triggerFailed", "触发失败"),
    ("notify.configUpdated", "通知配置已更新"),
    ("notify.noUpdateFields", "请求里没有要更新的通知配置字段"),
    ("notify.configUnavailable", "配置系统不可用"),
    ("notify.updateFailed", "更新失败"),
    ("notify.invalidFieldValue", "以下字段的值无效：{fields}"),
    ("notify.getFailed", "获取配置失败"),
    ("notify.newRequestTitle", "AI 有新提问"),
    ("notify.barkTestTitle", "AI Intervention Agent 测试"),
    (
        "notify.barkTestBody",
        "这是一条测试推送。能看到这条消息，说明 Bark 正常。",
    ),
];

const ZH_TW: &[(&str, &str)] = &[
    ("feedback.submitted", "回覆已傳送"),
    (
        "feedback.bodyMustBeJson",
        "請求主體必須是有效的 JSON，並帶上 Content-Type: application/json",
    ),
    (
        "feedback.bodyMustBeObject",
        "請求主體必須是 JSON 物件，不能是陣列或單一值",
    ),
    (
        "feedback.bodyMustBeForm",
        "請求中沒有答案：請傳送表單（multipart/form-data 或 application/x-www-form-urlencoded），並帶有 feedback_text 和／或 selected_options，或放在 image_0、image_1 等欄位中的圖片檔案",
    ),
    (
        "feedback.payloadTooLarge",
        "請求主體超過伺服器允許的上限（{limit}）",
    ),
    (
        "feedback.requestLimitsExceeded",
        "請求超出伺服器限制（總計 {limit}，每個文字欄位 {field_limit}，最多 {parts} 個表單欄位）",
    ),
    (
        "feedback.alreadyAnswered",
        "這則提問已經回覆過了，這次的回覆沒有傳送",
    ),
    ("feedback.missingPrompt", "缺少欄位：prompt"),
    ("feedback.promptMustBeString", "欄位 prompt 必須是字串"),
    (
        "feedback.optionsMustBeArray",
        "欄位 predefined_options 必須是陣列",
    ),
    (
        "feedback.timeoutMustBeInt",
        "欄位 auto_resubmit_timeout 必須是整數（秒）",
    ),
    ("feedback.contentUpdated", "內容已更新"),
    ("feedback.serverError", "伺服器內部錯誤"),
    ("server.shuttingDown", "服務即將關閉"),
    ("notify.testSuccess", "測試推播已傳送，請在 iPhone 上查看"),
    ("notify.deviceKeyEmpty", "Device Key 不能為空"),
    ("notify.sendFailedDetail", "Bark 推播傳送失敗：{detail}"),
    (
        "notify.sendFailedConfig",
        "Bark 推播傳送失敗，請檢查 Bark 設定",
    ),
    ("notify.systemUnavailable", "通知系統無法使用"),
    ("notify.testFailed", "測試失敗"),
    ("notify.countZero", "count=0，已忽略"),
    ("notify.systemDegraded", "通知系統無法使用，已降級"),
    ("notify.globalOff", "通知總開關未開啟，已忽略"),
    ("notify.barkDisabled", "Bark 未啟用，已忽略"),
    ("notify.barkKeyEmpty", "bark_device_key 為空，已忽略"),
    ("notify.notTriggered", "通知未觸發（可能已停用）"),
    ("notify.triggerFailed", "觸發失敗"),
    ("notify.configUpdated", "通知設定已更新"),
    ("notify.noUpdateFields", "請求中沒有要更新的通知設定欄位"),
    ("notify.configUnavailable", "設定系統無法使用"),
    ("notify.updateFailed", "更新失敗"),
    ("notify.invalidFieldValue", "以下欄位的值無效：{fields}"),
    ("notify.getFailed", "取得設定失敗"),
    ("notify.newRequestTitle", "AI 有新提問"),
    ("notify.barkTestTitle", "AI Intervention Agent 測試"),
    (
        "notify.barkTestBody",
        "這是一則測試推播。能看到這則訊息，代表 Bark 正常。",
    ),
];

/// The table of one language. An unknown language has no table of its own: the caller falls
/// back to English.
pub fn table(lang: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match lang {
        "en" => Some(EN),
        "zh-CN" => Some(ZH_CN),
        "zh-TW" => Some(ZH_TW),
        _ => None,
    }
}

/// The text of `key` in `lang`, or `None` when that table has no such key.
pub fn lookup(lang: &str, key: &str) -> Option<&'static str> {
    table(lang)?
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, text)| *text)
}
