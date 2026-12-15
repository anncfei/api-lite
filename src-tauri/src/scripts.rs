use crate::models::{ScriptOutcome, TestResult};
use rquickjs::{Context, Runtime};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const CHAI_JS: &str = include_str!("../assets/chai.js");
const SCRIPT_TIMEOUT_MS: u64 = 1500;

fn json_literal(value: &serde_json::Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

fn map_literal(map: &HashMap<String, String>) -> String {
    serde_json::to_string(map).unwrap_or_else(|_| "{}".to_string())
}

fn prelude(
    request: &serde_json::Value,
    response: &serde_json::Value,
    vars: &HashMap<String, String>,
    env: &HashMap<String, String>,
    collection: &HashMap<String, String>,
    globals: &HashMap<String, String>,
    secret_values: &[String],
) -> String {
    format!(
        r#"
var __request = {request};
var __response = {response};
var __vars = {vars};
var __env = {env};
var __collection = {collection};
var __globals = {globals};
var __logs = [];
var __tests = [];
var __saved = {{ variables: {{}}, environment: {{}}, collection: {{}}, globals: {{}} }};
var __removed = {{ variables: {{}}, environment: {{}}, collection: {{}}, globals: {{}} }};
var __scriptError = null;
var __secretRead = false;
var __secretValues = {secrets};
var __isSecret = function(v) {{
  if (v === null || typeof v === "undefined") return false;
  for (var i = 0; i < __secretValues.length; i++) {{
    if (String(v) === __secretValues[i] || String(v).indexOf(__secretValues[i]) !== -1) return true;
  }}
  return false;
}};
var __respHeaders = __response && Array.isArray(__response.headers) ? __response.headers : [];
if (__response) {{
  var __rawText = typeof __response.text === "string" ? __response.text : "";
  var __rawJson = (__response.json === null || typeof __response.json === "undefined") ? null : __response.json;
  __response.headers = {{
    get: function(k) {{
      var lower = String(k).toLowerCase();
      for (var i = 0; i < __respHeaders.length; i++) {{
        if (String(__respHeaders[i].key).toLowerCase() === lower) return __respHeaders[i].value;
      }}
      return null;
    }},
    has: function(k) {{ return this.get(k) !== null; }},
    toObject: function() {{
      var o = {{}};
      for (var i = 0; i < __respHeaders.length; i++) o[__respHeaders[i].key] = __respHeaders[i].value;
      return o;
    }}
  }};
  __response.text = function() {{ return __rawText; }};
  __response.json = function() {{
    if (__rawJson === null) throw new Error("响应不是有效 JSON");
    return __rawJson;
  }};
  __response.reason = function() {{ return __response.status || ""; }};
}}
var __reqHeaders = __request && Array.isArray(__request.headers) ? __request.headers : [];
if (__request) {{
  __request.headers = __reqHeaders;
  __request.headers.add = function(h) {{ __reqHeaders.push(h); }};
  __request.headers.upsert = function(h) {{
    var lower = String(h.key).toLowerCase();
    for (var i = 0; i < __reqHeaders.length; i++) {{
      if (String(__reqHeaders[i].key).toLowerCase() === lower) {{ __reqHeaders[i].value = h.value; return; }}
    }}
    __reqHeaders.push(h);
  }};
  __request.headers.remove = function(k) {{
    var lower = String(k).toLowerCase();
    for (var i = __reqHeaders.length - 1; i >= 0; i--) {{
      if (String(__reqHeaders[i].key).toLowerCase() === lower) __reqHeaders.splice(i, 1);
    }}
  }};
}}
var __lookup = function(store, initial, removed, key) {{
  if (removed[key]) return undefined;
  if (Object.prototype.hasOwnProperty.call(store, key)) return store[key];
  if (Object.prototype.hasOwnProperty.call(initial, key)) return initial[key];
  return undefined;
}};
var pm = {{
  request: __request,
  response: __response,
  variables: {{
    get: function(k) {{ var v = __lookup(__saved.variables, __vars, __removed.variables, k); if (__isSecret(v)) __secretRead = true; return v; }},
    set: function(k, v) {{ __saved.variables[k] = String(v); delete __removed.variables[k]; }},
    unset: function(k) {{ delete __saved.variables[k]; __removed.variables[k] = true; }},
    has: function(k) {{ return this.get(k) !== undefined; }}
  }},
  environment: {{
    get: function(k) {{ var v = __lookup(__saved.environment, __env, __removed.environment, k); if (__isSecret(v)) __secretRead = true; return v; }},
    set: function(k, v) {{ __saved.environment[k] = String(v); delete __removed.environment[k]; }},
    unset: function(k) {{ delete __saved.environment[k]; __removed.environment[k] = true; }},
    has: function(k) {{ return this.get(k) !== undefined; }}
  }},
  collectionVariables: {{
    get: function(k) {{ var v = __lookup(__saved.collection, __collection, __removed.collection, k); if (__isSecret(v)) __secretRead = true; return v; }},
    set: function(k, v) {{ __saved.collection[k] = String(v); delete __removed.collection[k]; }},
    unset: function(k) {{ delete __saved.collection[k]; __removed.collection[k] = true; }},
    has: function(k) {{ return this.get(k) !== undefined; }}
  }},
  globals: {{
    get: function(k) {{ var v = __lookup(__saved.globals, __globals, __removed.globals, k); if (__isSecret(v)) __secretRead = true; return v; }},
    set: function(k, v) {{ __saved.globals[k] = String(v); delete __removed.globals[k]; }},
    unset: function(k) {{ delete __saved.globals[k]; __removed.globals[k] = true; }}
  }},
  test: function(name, fn) {{
    try {{
      fn();
      __tests.push({{ name: String(name), passed: true, error: null }});
    }} catch (e) {{
      __tests.push({{ name: String(name), passed: false, error: String((e && e.message) || e) }});
    }}
  }},
  expect: function() {{
    if (typeof chai === "undefined") throw new Error("断言库未加载");
    return chai.expect.apply(chai, arguments);
  }},
  sendRequest: function() {{
    return Promise.reject(new Error("pm.sendRequest 暂不支持，将在后续版本提供"));
  }}
}};
var console = {{
  log: function() {{
    var parts = [];
    for (var i = 0; i < arguments.length; i++) {{
      var a = arguments[i];
      parts.push(typeof a === "object" ? JSON.stringify(a) : String(a));
    }}
    if (__logs.length < 200) __logs.push(parts.join(" "));
  }},
  info: function() {{ this.log.apply(this, arguments); }},
  warn: function() {{ this.log.apply(this, arguments); }},
  error: function() {{ this.log.apply(this, arguments); }}
}};
globalThis.pm = pm;
globalThis.console = console;
globalThis.__collect = function() {{
  return JSON.stringify({{
    request: pm.request,
    tests: __tests,
    logs: __logs,
    variables: __saved.variables,
    envVars: __saved.environment,
    collectionVars: __saved.collection,
    globals: __saved.globals,
    removedVariables: Object.keys(__removed.variables),
    removedEnvVars: Object.keys(__removed.environment),
    removedCollectionVars: Object.keys(__removed.collection),
    removedGlobalVars: Object.keys(__removed.globals),
    error: __scriptError,
    secretRead: __secretRead
  }});
}};
"#,
        request = json_literal(request),
        response = json_literal(response),
        vars = map_literal(vars),
        env = map_literal(env),
        collection = map_literal(collection),
        globals = map_literal(globals),
        secrets = serde_json::to_string(secret_values).unwrap_or_else(|_| "[]".to_string()),
    )
}

fn parse_outcome(raw: &str) -> ScriptOutcome {
    let value: serde_json::Value =
        serde_json::from_str(raw).unwrap_or_else(|_| serde_json::json!({}));
    let tests = value
        .get("tests")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .map(|item| TestResult {
                    name: item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("测试")
                        .to_string(),
                    passed: item
                        .get("passed")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    error: item
                        .get("error")
                        .and_then(|v| v.as_str())
                        .map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default();
    let logs = value
        .get("logs")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let to_map = |key: &str| -> HashMap<String, String> {
        value
            .get(key)
            .and_then(|v| v.as_object())
            .map(|obj| {
                obj.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let string_list = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    ScriptOutcome {
        request: value.get("request").cloned(),
        tests,
        logs,
        variables: to_map("variables"),
        env_vars: to_map("envVars"),
        collection_vars: to_map("collectionVars"),
        global_vars: to_map("globals"),
        removed_variables: string_list("removedVariables"),
        removed_env_vars: string_list("removedEnvVars"),
        removed_collection_vars: string_list("removedCollectionVars"),
        removed_global_vars: string_list("removedGlobalVars"),
        warnings: Vec::new(),
        error: value
            .get("error")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        secret_read: value
            .get("secretRead")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    }
}

/// Run a Postman-style pre-request or test script in a QuickJS sandbox.
///
/// The script has no filesystem, network, process, or module access. Chai is
/// available through `pm.expect`, `pm.test` collects assertions, and the
/// `pm.variables|environment|collectionVariables` setters are merged back into
/// the request context.
#[allow(clippy::too_many_arguments)]
pub fn execute(
    _mode: &str,
    code: &str,
    request: &serde_json::Value,
    response: &serde_json::Value,
    variables: &HashMap<String, String>,
    env_vars: &HashMap<String, String>,
    collection_vars: &HashMap<String, String>,
    global_vars: &HashMap<String, String>,
) -> ScriptOutcome {
    execute_with_secrets(
        _mode,
        code,
        request,
        response,
        variables,
        env_vars,
        collection_vars,
        global_vars,
        &[],
    )
}

#[allow(clippy::too_many_arguments)]
pub fn execute_with_secrets(
    _mode: &str,
    code: &str,
    request: &serde_json::Value,
    response: &serde_json::Value,
    variables: &HashMap<String, String>,
    env_vars: &HashMap<String, String>,
    collection_vars: &HashMap<String, String>,
    global_vars: &HashMap<String, String>,
    secret_values: &[String],
) -> ScriptOutcome {
    let mut outcome = ScriptOutcome {
        request: None,
        tests: Vec::new(),
        logs: Vec::new(),
        variables: HashMap::new(),
        env_vars: HashMap::new(),
        collection_vars: HashMap::new(),
        global_vars: HashMap::new(),
        removed_variables: Vec::new(),
        removed_env_vars: Vec::new(),
        removed_collection_vars: Vec::new(),
        removed_global_vars: Vec::new(),
        warnings: Vec::new(),
        error: None,
        secret_read: false,
    };

    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(err) => {
            outcome.error = Some(format!("初始化脚本引擎失败: {err}"));
            return outcome;
        }
    };
    runtime.set_memory_limit(64 * 1024 * 1024);
    runtime.set_max_stack_size(1024 * 1024);

    let timed_out_flag = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + Duration::from_millis(SCRIPT_TIMEOUT_MS);
    let interrupt_flag = timed_out_flag.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        if Instant::now() >= deadline {
            interrupt_flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    })));

    let context = match Context::full(&runtime) {
        Ok(context) => context,
        Err(err) => {
            outcome.error = Some(format!("创建脚本上下文失败: {err}"));
            return outcome;
        }
    };

    let result = context.with(|ctx| -> Result<String, String> {
        let prelude = prelude(
            request,
            response,
            variables,
            env_vars,
            collection_vars,
            global_vars,
            secret_values,
        );
        ctx.eval::<(), _>(prelude.as_str())
            .map_err(|err| format!("初始化 pm API 失败: {err}"))?;
        ctx.eval::<(), _>("var module = { exports: {} }; var exports = module.exports;")
            .map_err(|err| format!("初始化断言模块失败: {err}"))?;
        if ctx.eval::<(), _>(CHAI_JS).is_err() {
            let _ = ctx.eval::<(), _>(
                r#"
                function __fallbackExpect(actual) {
                  return {
                    to: {
                      equal: function(expected) { if (actual !== expected) throw new Error("expected " + actual + " to equal " + expected); },
                      eql: function(expected) { if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error("expected values to be deeply equal"); },
                      be: {
                        true: (function() { if (actual !== true) throw new Error("expected true"); })(),
                        false: (function() { if (actual !== false) throw new Error("expected false"); })(),
                        null: (function() { if (actual !== null) throw new Error("expected null"); })(),
                        undefined: (function() { if (actual !== undefined) throw new Error("expected undefined"); })()
                      },
                      include: function(expected) { if (String(actual).indexOf(String(expected)) === -1) throw new Error("expected value to include " + expected); },
                      have: { property: function(p) { if (!(p in Object(actual))) throw new Error("expected property " + p); } }
                    }
                  };
                }
                var chai = { expect: __fallbackExpect };
                "#
            );
        } else {
            let _ = ctx.eval::<(), _>("var chai = module.exports;");
        }        let wrapped = format!("(function() {{\n{code}\n}})();");
        let script_result = ctx.eval::<(), _>(wrapped.as_str());
        let timed_out = timed_out_flag.load(Ordering::SeqCst);
        let script_error = script_result.err().map(|err| err.to_string());

        let collected = ctx
            .eval::<String, _>("__collect()")
            .map_err(|err| format!("读取脚本结果失败: {err}"))?;
        let mut parsed = serde_json::from_str::<serde_json::Value>(&collected)
            .map_err(|err| format!("解析脚本结果失败: {err}"))?;
        if let Some(error) = script_error {
            parsed["error"] = serde_json::Value::String(if timed_out || error.contains("interrupted") {
                format!("脚本执行超时（>{SCRIPT_TIMEOUT_MS}ms）")
            } else {
                error
            });
        }
        Ok(parsed.to_string())
    });

    match result {
        Ok(raw) => {
            let mut parsed = parse_outcome(&raw);
            if parsed.error.is_none() {
                parsed.error = None;
            }
            parsed.logs.truncate(200);
            outcome = parsed;
        }
        Err(err) => {
            outcome.error = Some(err);
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_pm_tests_and_updates_environment() {
        let outcome = execute(
            "test",
            "pm.environment.set('token', 'abc'); pm.globals.set('tenant', 'acme'); pm.test('status is 200', function(){ pm.expect(pm.response.code).to.equal(200); });",
            &serde_json::json!({"method": "GET", "url": "https://example.com"}),
            &serde_json::json!({"code": 200, "headers": [], "json": {"ok": true}, "text": "{}"}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert_eq!(outcome.tests.len(), 1);
        assert!(outcome.tests[0].passed);
        assert_eq!(
            outcome.env_vars.get("token").map(String::as_str),
            Some("abc")
        );
        assert_eq!(
            outcome.global_vars.get("tenant").map(String::as_str),
            Some("acme")
        );
    }

    #[test]
    fn reports_assertion_failures() {
        let outcome = execute(
            "test",
            "pm.test('fails', function(){ pm.expect(1).to.equal(2); });",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &empty_map(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert_eq!(outcome.tests.len(), 1);
        assert!(!outcome.tests[0].passed);
    }

    #[test]
    fn reports_unset_tombstones() {
        let mut env = HashMap::new();
        env.insert("token".to_string(), "abc".to_string());
        let mut globals = HashMap::new();
        globals.insert("tenant".to_string(), "acme".to_string());
        let outcome = execute(
            "test",
            "pm.environment.unset('token'); pm.globals.unset('tenant');",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &env,
            &HashMap::new(),
            &globals,
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(outcome.removed_env_vars.iter().any(|key| key == "token"));
        assert!(outcome
            .removed_global_vars
            .iter()
            .any(|key| key == "tenant"));
        assert!(outcome.env_vars.is_empty());
        assert!(outcome.global_vars.is_empty());
    }

    #[test]
    fn unset_then_get_is_undefined() {
        let mut env = HashMap::new();
        env.insert("token".to_string(), "abc".to_string());
        let mut vars = HashMap::new();
        vars.insert("runtime".to_string(), "r".to_string());
        let outcome = execute(
            "test",
            "pm.environment.unset('token'); pm.variables.unset('runtime'); pm.test('unset hides initial', function(){ pm.expect(pm.environment.get('token')).to.equal(undefined); pm.expect(pm.variables.get('runtime')).to.equal(undefined); });",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &vars,
            &env,
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(outcome.tests[0].passed, "{:?}", outcome.tests[0]);
        assert!(outcome.removed_env_vars.iter().any(|key| key == "token"));
        assert!(outcome.removed_variables.iter().any(|key| key == "runtime"));
    }

    #[test]
    fn outcome_only_contains_script_delta() {
        let mut env = HashMap::new();
        env.insert("base".to_string(), "keep".to_string());
        let outcome = execute(
            "test",
            "pm.environment.set('changed', '1');",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &env,
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert_eq!(outcome.env_vars.len(), 1);
        assert_eq!(
            outcome.env_vars.get("changed").map(String::as_str),
            Some("1")
        );
        assert!(!outcome.env_vars.contains_key("base"));
    }

    #[test]
    fn pm_response_text_and_json_are_readable() {
        let outcome = execute(
            "test",
            "pm.test('text is string', function(){ pm.expect(typeof pm.response.text()).to.equal('string'); pm.expect(pm.response.text()).to.include('ok'); }); pm.test('json is parsed', function(){ pm.expect(pm.response.json().ok).to.equal(true); });",
            &serde_json::json!({"method": "GET", "url": "https://example.com"}),
            &serde_json::json!({"code": 200, "headers": [], "json": {"ok": true}, "text": "{\"ok\":true}"}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert_eq!(outcome.tests.len(), 2);
        assert!(outcome.tests[0].passed, "{:?}", outcome.tests[0]);
        assert!(outcome.tests[1].passed, "{:?}", outcome.tests[1]);
    }

    #[test]
    fn pm_response_json_throws_for_invalid_body() {
        let outcome = execute(
            "test",
            "pm.test('invalid throws', function(){ var threw = false; try { pm.response.json(); } catch (e) { threw = true; } pm.expect(threw).to.equal(true); });",
            &serde_json::json!({"method": "GET", "url": "https://example.com"}),
            &serde_json::json!({"code": 200, "headers": [], "json": null, "text": "not-json"}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(outcome.tests[0].passed, "{:?}", outcome.tests[0]);
    }

    #[test]
    fn pm_response_exposes_status_and_reason() {
        let outcome = execute(
            "test",
            "pm.test('status', function(){ pm.expect(pm.response.code).to.equal(201); pm.expect(pm.response.reason()).to.equal('Created'); });",
            &serde_json::json!({}),
            &serde_json::json!({"code": 201, "status": "Created", "headers": [], "json": {}, "text": "{}"}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(outcome.tests[0].passed);
    }

    #[test]
    fn runtime_variables_override_environment() {
        let mut variables = HashMap::new();
        variables.insert("who".to_string(), "runtime".to_string());
        let mut env = HashMap::new();
        env.insert("who".to_string(), "environment".to_string());
        let outcome = execute(
            "test",
            "pm.test('precedence', function(){ pm.expect(pm.variables.get('who')).to.equal('runtime'); });",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &variables,
            &env,
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(outcome.tests[0].passed);
    }

    #[test]
    fn interrupts_infinite_script() {
        let started = Instant::now();
        let outcome = execute(
            "test",
            "while (true) {}",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        let error = outcome.error.unwrap_or_default();
        assert!(
            error.contains("超时") || error.contains("interrupted"),
            "unexpected error: {error}"
        );
    }

    fn empty_map() -> HashMap<String, String> {
        HashMap::new()
    }

    #[test]
    fn no_network_or_require() {
        let outcome = execute(
            "pre",
            "pm.test('no require', function(){ pm.expect(typeof require).to.equal('undefined'); });",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(outcome.tests[0].passed);
        let _ = empty_map();
    }

    #[test]
    fn reading_a_secret_marks_the_outcome_as_secret_read() {
        let mut env = HashMap::new();
        env.insert("apiToken".to_string(), "abc123".to_string());
        let outcome = execute_with_secrets(
            "pre",
            "pm.environment.set('copied', pm.environment.get('apiToken'));",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &env,
            &HashMap::new(),
            &HashMap::new(),
            &["abc123".to_string()],
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(outcome.secret_read);
        assert_eq!(
            outcome.env_vars.get("copied").map(String::as_str),
            Some("abc123")
        );
    }

    #[test]
    fn script_that_does_not_read_secrets_is_not_tainted() {
        let outcome = execute_with_secrets(
            "test",
            "pm.environment.set('visible', 'plain');",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &empty_map(),
            &HashMap::new(),
            &HashMap::new(),
            &["abc123".to_string()],
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(!outcome.secret_read);
        assert_eq!(
            outcome.env_vars.get("visible").map(String::as_str),
            Some("plain")
        );
    }
}
