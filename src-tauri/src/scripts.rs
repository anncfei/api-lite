use crate::models::{ScriptOutcome, ScriptRunnerControl, TestResult};
use rquickjs::{Context, Function, Object, Runtime};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

const CHAI_JS: &str = include_str!("../assets/chai.js");
const SCRIPT_TIMEOUT_MS: u64 = 1500;

const FALLBACK_CHAI_JS: &str = r#"(function () {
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
  return { expect: __fallbackExpect };
})()"#;

fn json_text_literal(value: &serde_json::Value) -> String {
    let raw = serde_json::to_string(value).unwrap_or_else(|_| "null".to_string());
    serde_json::to_string(&raw).unwrap_or_else(|_| "\"null\"".to_string())
}

fn map_text_literal(map: &HashMap<String, String>) -> String {
    let raw = serde_json::to_string(map).unwrap_or_else(|_| "{}".to_string());
    serde_json::to_string(&raw).unwrap_or_else(|_| "\"{}\"".to_string())
}

fn list_text_literal(list: &[String]) -> String {
    let raw = serde_json::to_string(list).unwrap_or_else(|_| "[]".to_string());
    serde_json::to_string(&raw).unwrap_or_else(|_| "\"[]\"".to_string())
}

const PRELUDE_TEMPLATE: &str = r#"(function (__chaiApi) {
  var __global = globalThis;
  var __Object = Object;
  var __create = __Object.create;
  var __freeze = __Object.freeze;
  var __keys = __Object.keys;
  var __defineProperty = __Object.defineProperty;
  var __isArray = Array.isArray;
  var __call = Function.prototype.call;
  var __bind = Function.prototype.bind;
  var __apply = __bind.call(__call, Function.prototype.apply);
  var __hasOwn = __bind.call(__call, Object.prototype.hasOwnProperty);
  var __pushItem = __bind.call(__call, Array.prototype.push);
  var __spliceItem = __bind.call(__call, Array.prototype.splice);
  var __joinItems = __bind.call(__call, Array.prototype.join);
  var __stringify = JSON.stringify;
  var __parse = JSON.parse;
  var __String = String;
  var __Function = Function;
  var __Error = Error;
  var __reject = Promise.reject.bind(Promise);
  var __chai = __freeze(__chaiApi);

  function __nullObject() {
    return __create(null);
  }

  function __toNullObject(source) {
    var out = __nullObject();
    if (source && typeof source === "object") {
      var keys = __keys(source);
      for (var i = 0; i < keys.length; i++) {
        out[keys[i]] = __String(source[keys[i]]);
      }
    }
    return out;
  }

  var __requestData = __parse(__APILITE_REQUEST__);
  var __responseData = __parse(__APILITE_RESPONSE__);
  var __initial = __nullObject();
  __initial.variables = __toNullObject(__parse(__APILITE_VARS__));
  __initial.environment = __toNullObject(__parse(__APILITE_ENV__));
  __initial.collection = __toNullObject(__parse(__APILITE_COLLECTION__));
  __initial.globals = __toNullObject(__parse(__APILITE_GLOBALS__));
  var __saved = __nullObject();
  __saved.variables = __nullObject();
  __saved.environment = __nullObject();
  __saved.collection = __nullObject();
  __saved.globals = __nullObject();
  var __removed = __nullObject();
  __removed.variables = __nullObject();
  __removed.environment = __nullObject();
  __removed.collection = __nullObject();
  __removed.globals = __nullObject();
  var __logs = [];
  var __tests = [];
  var __secretRead = false;
  var __nextRequestSet = false;
  var __nextRequest = null;
  var __legacyPostmanUsed = false;
  var __secretValues = [];
  var __rawSecrets = __parse(__APILITE_SECRETS__);
  if (__isArray(__rawSecrets)) {
    for (var __s = 0; __s < __rawSecrets.length; __s++) {
      if (typeof __rawSecrets[__s] === "string" && __rawSecrets[__s].length > 0) {
        __pushItem(__secretValues, __rawSecrets[__s]);
      }
    }
  }

  function __isSecret(value) {
    if (value === null || typeof value === "undefined") return false;
    var text = __String(value);
    for (var i = 0; i < __secretValues.length; i++) {
      if (text === __secretValues[i]) return true;
    }
    return false;
  }

  function __lookup(saved, initial, removed, key) {
    if (__hasOwn(removed, key)) return undefined;
    if (__hasOwn(saved, key)) return saved[key];
    if (__hasOwn(initial, key)) return initial[key];
    return undefined;
  }

  function __makeScope(saved, initial, removed) {
    return __freeze({
      get: function (k) {
        var value = __lookup(saved, initial, removed, k);
        if (__isSecret(value)) __secretRead = true;
        return value;
      },
      set: function (k, v) {
        saved[k] = __String(v);
        delete removed[k];
      },
      unset: function (k) {
        delete saved[k];
        removed[k] = true;
      },
      has: function (k) {
        var value = __lookup(saved, initial, removed, k);
        if (__isSecret(value)) __secretRead = true;
        return value !== undefined;
      }
    });
  }

  var __respHeaders = __responseData && __isArray(__responseData.headers) ? __responseData.headers : [];
  if (__responseData) {
    var __rawText = typeof __responseData.text === "string" ? __responseData.text : "";
    var __rawJson = (__responseData.json === null || typeof __responseData.json === "undefined") ? null : __responseData.json;
    __responseData.headers = __freeze({
      get: function (k) {
        var lower = __String(k).toLowerCase();
        for (var i = 0; i < __respHeaders.length; i++) {
          if (__String(__respHeaders[i].key).toLowerCase() === lower) return __respHeaders[i].value;
        }
        return null;
      },
      has: function (k) { return this.get(k) !== null; },
      toObject: function () {
        var o = {};
        for (var i = 0; i < __respHeaders.length; i++) o[__respHeaders[i].key] = __respHeaders[i].value;
        return o;
      }
    });
    __responseData.text = function () { return __rawText; };
    __responseData.json = function () {
      if (__rawJson === null) throw new __Error("响应不是有效 JSON");
      return __rawJson;
    };
    __responseData.reason = function () { return __responseData.status || ""; };
  }

  var __reqHeaders = __requestData && __isArray(__requestData.headers) ? __requestData.headers : [];
  if (__requestData) {
    __requestData.headers = __reqHeaders;
    __requestData.headers.add = function (h) { __pushItem(__reqHeaders, h); };
    __requestData.headers.upsert = function (h) {
      var lower = __String(h.key).toLowerCase();
      for (var i = 0; i < __reqHeaders.length; i++) {
        if (__String(__reqHeaders[i].key).toLowerCase() === lower) {
          __reqHeaders[i].value = h.value;
          return;
        }
      }
      __pushItem(__reqHeaders, h);
    };
    __requestData.headers.remove = function (k) {
      var lower = __String(k).toLowerCase();
      for (var i = __reqHeaders.length - 1; i >= 0; i--) {
        if (__String(__reqHeaders[i].key).toLowerCase() === lower) __spliceItem(__reqHeaders, i, 1);
      }
    };
  }

  function __log(args) {
    if (__logs.length >= 200) return;
    var parts = [];
    for (var i = 0; i < args.length; i++) {
      var a = args[i];
      __pushItem(parts, typeof a === "object" ? __stringify(a) : __String(a));
    }
    __pushItem(__logs, __joinItems(parts, " "));
  }

  var __console = __freeze({
    log: function () { __log(arguments); },
    info: function () { __log(arguments); },
    warn: function () { __log(arguments); },
    error: function () { __log(arguments); }
  });

  function __setNextRequest(value) {
    if (value !== null && (typeof value !== "string" || value.length === 0)) {
      throw new __Error("setNextRequest 需要一个非空字符串或 null");
    }
    __nextRequestSet = true;
    __nextRequest = value;
  }

  var __pm = __freeze({
    request: __requestData,
    response: __responseData,
    variables: __makeScope(__saved.variables, __initial.variables, __removed.variables),
    environment: __makeScope(__saved.environment, __initial.environment, __removed.environment),
    collectionVariables: __makeScope(__saved.collection, __initial.collection, __removed.collection),
    globals: __makeScope(__saved.globals, __initial.globals, __removed.globals),
    test: function (name, fn) {
      try {
        fn();
        __pushItem(__tests, { name: __String(name), passed: true, error: null });
      } catch (e) {
        __pushItem(__tests, { name: __String(name), passed: false, error: __String((e && e.message) || e) });
      }
    },
    expect: function () {
      return __apply(__chai.expect, __chai, arguments);
    },
    sendRequest: function () {
      return __reject(new __Error("pm.sendRequest 暂不支持，将在后续版本提供"));
    },
    execution: __freeze({
      setNextRequest: function (value) {
        __setNextRequest(value);
      }
    })
  });
  var __legacyPostman = __freeze({
    setNextRequest: function (value) {
      __legacyPostmanUsed = true;
      return __setNextRequest(value);
    }
  });

  function __installGlobal(name, value) {
    __defineProperty(__global, name, {
      value: value,
      writable: false,
      configurable: false,
      enumerable: true
    });
  }
  __installGlobal("pm", __pm);
  __installGlobal("console", __console);
  __installGlobal("chai", __chai);
  __installGlobal("postman", __legacyPostman);

  function __run(userCode) {
    var fn = __Function(userCode);
    return fn();
  }

  function __collectInternal() {
    return __stringify({
      request: __requestData,
      tests: __tests,
      logs: __logs,
      variables: __saved.variables,
      envVars: __saved.environment,
      collectionVars: __saved.collection,
      globals: __saved.globals,
      removedVariables: __keys(__removed.variables),
      removedEnvVars: __keys(__removed.environment),
      removedCollectionVars: __keys(__removed.collection),
      removedGlobalVars: __keys(__removed.globals),
      error: null,
      secretRead: __secretRead,
      runnerControl: (__nextRequestSet || __legacyPostmanUsed) ? {
        nextRequestSet: __nextRequestSet,
        nextRequest: __nextRequest,
        legacyPostmanApi: __legacyPostmanUsed
      } : null
    });
  }

  return __freeze({ run: __run, collect: __collectInternal });
})"#;

fn prelude(
    request: &serde_json::Value,
    response: &serde_json::Value,
    vars: &HashMap<String, String>,
    env: &HashMap<String, String>,
    collection: &HashMap<String, String>,
    globals: &HashMap<String, String>,
    secret_values: &[String],
) -> String {
    let replacements: [(&str, String); 7] = [
        ("__APILITE_REQUEST__", json_text_literal(request)),
        ("__APILITE_RESPONSE__", json_text_literal(response)),
        ("__APILITE_VARS__", map_text_literal(vars)),
        ("__APILITE_ENV__", map_text_literal(env)),
        ("__APILITE_COLLECTION__", map_text_literal(collection)),
        ("__APILITE_GLOBALS__", map_text_literal(globals)),
        ("__APILITE_SECRETS__", list_text_literal(secret_values)),
    ];
    let mut out = String::with_capacity(PRELUDE_TEMPLATE.len() + 4096);
    let mut rest = PRELUDE_TEMPLATE;
    while !rest.is_empty() {
        match rest.find("__APILITE_") {
            Some(index) => {
                out.push_str(&rest[..index]);
                let tail = &rest[index..];
                if let Some((placeholder, value)) = replacements
                    .iter()
                    .find(|(placeholder, _)| tail.starts_with(placeholder))
                {
                    out.push_str(value);
                    rest = &tail[placeholder.len()..];
                } else {
                    out.push_str("__APILITE_");
                    rest = &tail["__APILITE_".len()..];
                }
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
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
        runner_control: value.get("runnerControl").and_then(|control| {
            if control.is_null() {
                return None;
            }
            let legacy_postman_api = control
                .get("legacyPostmanApi")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let next_request_set = control
                .get("nextRequestSet")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !next_request_set && !legacy_postman_api {
                return None;
            }
            Some(ScriptRunnerControl {
                next_request_set,
                next_request: control
                    .get("nextRequest")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                legacy_postman_api,
            })
        }),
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
    execute_with_secrets_cancellable(
        _mode,
        code,
        request,
        response,
        variables,
        env_vars,
        collection_vars,
        global_vars,
        secret_values,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn execute_with_secrets_cancellable(
    _mode: &str,
    code: &str,
    request: &serde_json::Value,
    response: &serde_json::Value,
    variables: &HashMap<String, String>,
    env_vars: &HashMap<String, String>,
    collection_vars: &HashMap<String, String>,
    global_vars: &HashMap<String, String>,
    secret_values: &[String],
    cancel: Option<&CancellationToken>,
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
        runner_control: None,
    };

    if cancel.map(CancellationToken::is_cancelled).unwrap_or(false) {
        outcome.error = Some("脚本执行已取消".to_string());
        return outcome;
    }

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
    let cancelled_flag = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + Duration::from_millis(SCRIPT_TIMEOUT_MS);
    let interrupt_flag = timed_out_flag.clone();
    let interrupt_cancelled = cancelled_flag.clone();
    let interrupt_cancel = cancel.cloned();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        if interrupt_cancel
            .as_ref()
            .map(CancellationToken::is_cancelled)
            .unwrap_or(false)
        {
            interrupt_cancelled.store(true, Ordering::SeqCst);
            true
        } else if Instant::now() >= deadline {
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
        if cancel.map(CancellationToken::is_cancelled).unwrap_or(false) {
            return Err("脚本执行已取消".to_string());
        }
        let prelude = prelude(
            request,
            response,
            variables,
            env_vars,
            collection_vars,
            global_vars,
            secret_values,
        );
        let prelude_fn = ctx
            .eval::<Function, _>(prelude.as_str())
            .map_err(|err| format!("初始化 pm API 失败: {err}"))?;
        ctx.eval::<(), _>("var module = { exports: {} }; var exports = module.exports;")
            .map_err(|err| format!("初始化断言模块失败: {err}"))?;
        let chai_object = if ctx.eval::<(), _>(CHAI_JS).is_ok() {
            ctx.eval::<rquickjs::Value, _>("module.exports")
                .ok()
                .and_then(|value| value.into_object())
        } else {
            None
        };
        let chai: Object = match chai_object {
            Some(object) => object,
            None => ctx
                .eval::<Object, _>(FALLBACK_CHAI_JS)
                .map_err(|err| format!("初始化断言库失败: {err}"))?,
        };
        let api: Object = prelude_fn
            .call((chai,))
            .map_err(|err| format!("初始化 pm API 失败: {err}"))?;
        let run: Function = api
            .get("run")
            .map_err(|err| format!("初始化脚本入口失败: {err}"))?;
        let collect: Function = api
            .get("collect")
            .map_err(|err| format!("初始化脚本结果入口失败: {err}"))?;
        if cancel.map(CancellationToken::is_cancelled).unwrap_or(false) {
            return Err("脚本执行已取消".to_string());
        }
        let script_result: Result<(), String> =
            run.call((code.to_string(),)).map_err(|err| err.to_string());
        let timed_out = timed_out_flag.load(Ordering::SeqCst);
        let cancelled = cancelled_flag.load(Ordering::SeqCst)
            || cancel.map(CancellationToken::is_cancelled).unwrap_or(false);
        let script_error = script_result.err().map(|err| err.to_string());
        let script_error = script_error.or_else(|| {
            if timed_out {
                Some(format!("脚本执行超时（>{SCRIPT_TIMEOUT_MS}ms）"))
            } else {
                None
            }
        });
        let script_error = script_error.map(|error| {
            if cancelled {
                "脚本执行已取消".to_string()
            } else if timed_out || error.contains("interrupted") {
                format!("脚本执行超时（>{SCRIPT_TIMEOUT_MS}ms）")
            } else {
                error
            }
        });

        let collected = collect
            .call::<_, String>(())
            .map_err(|err| format!("读取脚本结果失败: {err}"))?;
        let mut parsed = serde_json::from_str::<serde_json::Value>(&collected)
            .map_err(|err| format!("解析脚本结果失败: {err}"))?;
        if let Some(error) = script_error {
            parsed["error"] = serde_json::Value::String(error);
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

    #[test]
    fn secret_matching_is_exact_not_substring() {
        let mut env = HashMap::new();
        env.insert("part".to_string(), "abc".to_string());
        env.insert("exact".to_string(), "abc123".to_string());
        let outcome = execute_with_secrets(
            "pre",
            "pm.environment.get('part');",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &env,
            &HashMap::new(),
            &HashMap::new(),
            &["abc123".to_string()],
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert!(!outcome.secret_read);

        let outcome = execute_with_secrets(
            "pre",
            "pm.environment.get('exact');",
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
    }

    #[test]
    fn globals_are_frozen_and_internal_state_cannot_be_overwritten() {
        let outcome = execute_with_secrets(
            "test",
            r#"
            var originalResponse = pm.response;
            try { pm.response = null; } catch (e) {}
            pm.test('pm is frozen', function () {
                pm.expect(pm.response).to.equal(originalResponse);
                pm.expect(pm.response === null).to.equal(false);
            });
            pm.test('logs unaffected', function () { pm.expect(Array.isArray(globalThis.__logs)).to.equal(false); });
            globalThis.__secretRead = false;
            globalThis.__tests = [];
            __isSecret = function () { return true; };
            pm.environment.set('value', 'plain');
            "#,
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &["secret".to_string()],
        );
        assert!(outcome.error.is_none(), "{:?}", outcome.error);
        assert_eq!(outcome.tests.len(), 2);
        assert!(outcome.tests.iter().all(|test| test.passed));
        assert!(!outcome.secret_read);
        assert_eq!(
            outcome.env_vars.get("value").map(String::as_str),
            Some("plain")
        );
    }

    #[test]
    fn cancelled_before_start_does_not_run_script() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let outcome = execute_with_secrets_cancellable(
            "pre",
            "pm.environment.set('ran', 'yes');",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &[],
            Some(&cancel),
        );
        assert_eq!(outcome.error.as_deref(), Some("脚本执行已取消"));
        assert!(outcome.env_vars.is_empty());
    }

    #[test]
    fn interrupts_script_on_cancellation_before_timeout() {
        let cancel = CancellationToken::new();
        let thread_cancel = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            thread_cancel.cancel();
        });
        let started = Instant::now();
        let outcome = execute_with_secrets_cancellable(
            "test",
            "while (true) {}",
            &serde_json::json!({}),
            &serde_json::json!({}),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            &[],
            Some(&cancel),
        );
        assert!(started.elapsed() < Duration::from_millis(1000));
        assert_eq!(outcome.error.as_deref(), Some("脚本执行已取消"));
    }
}
