//! Pure-Rust WebAssembly integration powered by `wasmi` 2.0.6 interpreter.
//!
//! Zero C/C++, zero JIT (W^X safe on Android ARM64), `#![forbid(unsafe_code)]`.
//! Exposes `WebAssembly.validate`, `WebAssembly.compile`, `WebAssembly.instantiate`,
//! `WebAssembly.Module`, `WebAssembly.Instance`, and `WebAssembly.Memory` foundations.

use std::cell::RefCell;
use std::collections::HashMap;

use boa_engine::object::builtins::JsArray;
use boa_engine::property::Attribute;
use boa_engine::{
    Context, JsArgs, JsNativeError, JsObject, JsResult, JsValue, NativeFunction, Source, js_string,
};
use wasmi::{Engine, Extern, F32, F64, Instance, Linker, Memory, Module, Store, Val};

struct StoredInstance {
    store: Store<()>,
    instance: Instance,
}

#[derive(Default)]
struct WasmRegistry {
    engine: Engine,
    next_id: u32,
    modules: HashMap<u32, Module>,
    instances: HashMap<u32, StoredInstance>,
    memories: HashMap<u32, (u32, Memory)>, // mem_handle -> (inst_handle, Memory)
}

impl WasmRegistry {
    fn alloc_id(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }
}

thread_local! {
    static WASM_REG: RefCell<WasmRegistry> = RefCell::new(WasmRegistry::default());
}

fn read_bytes_arg(arg: &JsValue, ctx: &mut Context) -> JsResult<Vec<u8>> {
    let Some(obj) = arg.as_object() else {
        return Err(JsNativeError::typ()
            .with_message("WebAssembly expects a byte array or Uint8Array")
            .into());
    };
    let len = obj.get(js_string!("length"), ctx)?.to_number(ctx)?.max(0.0) as usize;
    if len > 16 * 1024 * 1024 {
        return Err(JsNativeError::range()
            .with_message("WebAssembly binary exceeded 16 MiB limit")
            .into());
    }
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let v = obj.get(i as u32, ctx)?.to_number(ctx).unwrap_or(0.0);
        out.push(v as u8);
    }
    Ok(out)
}

fn host_wasm_validate(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let Ok(bytes) = read_bytes_arg(args.get_or_undefined(0), ctx) else {
        return Ok(JsValue::from(false));
    };
    let ok = WASM_REG.with(|r| Module::validate(&r.borrow().engine, &bytes).is_ok());
    Ok(JsValue::from(ok))
}

fn host_wasm_compile(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let bytes = read_bytes_arg(args.get_or_undefined(0), ctx)?;
    let mid = WASM_REG.with(|r| -> Result<u32, String> {
        let mut reg = r.borrow_mut();
        let module = Module::new(&reg.engine, &bytes).map_err(|e| format!("wasm compile: {e}"))?;
        let id = reg.alloc_id();
        reg.modules.insert(id, module);
        Ok(id)
    });
    match mid {
        Ok(id) => Ok(JsValue::from(id as i32)),
        Err(e) => Err(JsNativeError::error().with_message(e).into()),
    }
}

fn host_wasm_instantiate_mod(
    _: &JsValue,
    args: &[JsValue],
    ctx: &mut Context,
) -> JsResult<JsValue> {
    let mod_id = args.get_or_undefined(0).to_number(ctx).unwrap_or(0.0) as u32;
    type InstInfo = (u32, Vec<String>, Vec<(String, u32)>);
    let info = WASM_REG.with(|r| -> Result<InstInfo, String> {
        let mut reg = r.borrow_mut();
        let module = reg
            .modules
            .get(&mod_id)
            .cloned()
            .ok_or_else(|| "invalid WebAssembly.Module handle".to_string())?;
        let mut store = Store::new(&reg.engine, ());
        let linker = <Linker<()>>::new(&reg.engine);
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| format!("wasm instantiate: {e}"))?;
        let mut funcs = Vec::new();
        let mut mems = Vec::new();
        for exp in instance.exports(&store) {
            let name = exp.name().to_string();
            match exp.into_extern() {
                Extern::Func(_) => funcs.push(name),
                Extern::Memory(m) => mems.push((name, m)),
                _ => {}
            }
        }
        let iid = reg.alloc_id();
        let mut mem_handles = Vec::new();
        for (name, m) in mems {
            let mh = reg.alloc_id();
            reg.memories.insert(mh, (iid, m));
            mem_handles.push((name, mh));
        }
        reg.instances
            .insert(iid, StoredInstance { store, instance });
        Ok((iid, funcs, mem_handles))
    });
    match info {
        Ok((iid, funcs, mems)) => {
            let out = JsObject::with_object_proto(ctx.intrinsics());
            let _ = out.set(js_string!("handle"), JsValue::from(iid as i32), false, ctx);
            let f_arr =
                JsArray::from_iter(funcs.into_iter().map(|s| JsValue::from(js_string!(s))), ctx);
            let _ = out.set(js_string!("funcs"), f_arr, false, ctx);
            let m_obj = JsObject::with_object_proto(ctx.intrinsics());
            for (name, mh) in mems {
                let _ = m_obj.set(js_string!(name), JsValue::from(mh as i32), false, ctx);
            }
            let _ = out.set(js_string!("memories"), m_obj, false, ctx);
            Ok(out.into())
        }
        Err(e) => Err(JsNativeError::error().with_message(e).into()),
    }
}

fn host_wasm_call(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let inst_id = args.get_or_undefined(0).to_number(ctx).unwrap_or(0.0) as u32;
    let name = args
        .get_or_undefined(1)
        .to_string(ctx)?
        .to_std_string_escaped();
    let call_args_js = args.get_or_undefined(2);
    let mut raw_nums = Vec::new();
    if let Some(arr) = call_args_js.as_object() {
        let len = arr
            .get(js_string!("length"), ctx)?
            .to_number(ctx)
            .unwrap_or(0.0) as usize;
        for i in 0..len {
            raw_nums.push(arr.get(i as u32, ctx)?.to_number(ctx).unwrap_or(0.0));
        }
    }

    let res = WASM_REG.with(|r| -> Result<Option<Val>, String> {
        let mut reg = r.borrow_mut();
        let entry = reg
            .instances
            .get_mut(&inst_id)
            .ok_or_else(|| "invalid WebAssembly.Instance handle".to_string())?;
        let func = entry
            .instance
            .get_func(&entry.store, &name)
            .ok_or_else(|| format!("missing wasm export function '{name}'"))?;
        let ty = func.ty(&entry.store);
        let params: Vec<Val> = ty
            .params()
            .iter()
            .enumerate()
            .map(|(i, pty)| {
                let n = raw_nums.get(i).copied().unwrap_or(0.0);
                match pty {
                    wasmi::ValType::I32 => Val::I32(n as i32),
                    wasmi::ValType::I64 => Val::I64(n as i64),
                    wasmi::ValType::F32 => Val::F32(F32::from(n as f32)),
                    wasmi::ValType::F64 => Val::F64(F64::from(n)),
                    _ => Val::I32(0),
                }
            })
            .collect();
        let mut results = vec![Val::I32(0); ty.results().len()];
        func.call(&mut entry.store, &params, &mut results)
            .map_err(|e| format!("wasm trap in '{name}': {e}"))?;
        Ok(results.into_iter().next())
    });

    match res {
        Ok(Some(Val::I32(v))) => Ok(JsValue::from(v)),
        Ok(Some(Val::I64(v))) => Ok(JsValue::from(v as f64)),
        Ok(Some(Val::F32(v))) => Ok(JsValue::from(f32::from(v) as f64)),
        Ok(Some(Val::F64(v))) => Ok(JsValue::from(f64::from(v))),
        Ok(_) => Ok(JsValue::undefined()),
        Err(e) => Err(JsNativeError::error().with_message(e).into()),
    }
}

fn host_wasm_mem_size(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let mh = args.get_or_undefined(0).to_number(ctx).unwrap_or(0.0) as u32;
    let bytes = WASM_REG.with(|r| {
        let reg = r.borrow();
        let &(iid, mem) = reg.memories.get(&mh)?;
        let inst = reg.instances.get(&iid)?;
        Some(mem.data_size(&inst.store) as i32)
    });
    Ok(JsValue::from(bytes.unwrap_or(0)))
}

fn host_wasm_mem_read(_: &JsValue, args: &[JsValue], ctx: &mut Context) -> JsResult<JsValue> {
    let mh = args.get_or_undefined(0).to_number(ctx).unwrap_or(0.0) as u32;
    let offset = args
        .get_or_undefined(1)
        .to_number(ctx)
        .unwrap_or(0.0)
        .max(0.0) as usize;
    let len = args
        .get_or_undefined(2)
        .to_number(ctx)
        .unwrap_or(0.0)
        .max(0.0) as usize;
    let slice = WASM_REG.with(|r| {
        let reg = r.borrow();
        let &(iid, mem) = reg.memories.get(&mh)?;
        let inst = reg.instances.get(&iid)?;
        let data = mem.data(&inst.store);
        let end = offset.saturating_add(len).min(data.len());
        Some(data.get(offset..end)?.to_vec())
    });
    let arr = JsArray::from_iter(
        slice
            .unwrap_or_default()
            .into_iter()
            .map(|b| JsValue::from(b as i32)),
        ctx,
    );
    Ok(arr.into())
}

const WASM_JS_BOOTSTRAP: &str = r#"
(function(g) {
  function WasmModule(handle) { this.__handle = handle; }
  function WasmInstance(handle, funcs, memories) {
    this.__handle = handle;
    const exp = {};
    for (const name of (funcs || [])) {
      exp[name] = (...a) => __cairn_wasm_call(handle, name, a);
    }
    for (const k of Object.keys(memories || {})) {
      const mh = memories[k];
      exp[k] = {
        get byteLength() { return __cairn_wasm_mem_size(mh); },
        readBytes(off, len) { return __cairn_wasm_mem_read(mh, Number(off)||0, Number(len)||0); }
      };
    }
    this.exports = exp;
  }
  g.WebAssembly = {
    Module: WasmModule,
    Instance: WasmInstance,
    validate(bytes) { return Boolean(__cairn_wasm_validate(bytes)); },
    compile(bytes) {
      return new Promise((resolve, reject) => {
        try { resolve(new WasmModule(__cairn_wasm_compile(bytes))); }
        catch (e) { reject(e); }
      });
    },
    instantiate(source, _imports) {
      return new Promise((resolve, reject) => {
        try {
          const mod = (source instanceof WasmModule) ? source : new WasmModule(__cairn_wasm_compile(source));
          const info = __cairn_wasm_instantiate_mod(mod.__handle);
          const instance = new WasmInstance(info.handle, info.funcs, info.memories);
          resolve((source instanceof WasmModule) ? instance : { module: mod, instance });
        } catch (e) { reject(e); }
      });
    },
  };
})(globalThis);
"#;

pub fn install_wasm(ctx: &mut Context) -> JsResult<()> {
    ctx.register_global_builtin_callable(
        js_string!("__cairn_wasm_validate"),
        1,
        NativeFunction::from_fn_ptr(host_wasm_validate),
    )?;
    ctx.register_global_builtin_callable(
        js_string!("__cairn_wasm_compile"),
        1,
        NativeFunction::from_fn_ptr(host_wasm_compile),
    )?;
    ctx.register_global_builtin_callable(
        js_string!("__cairn_wasm_instantiate_mod"),
        1,
        NativeFunction::from_fn_ptr(host_wasm_instantiate_mod),
    )?;
    ctx.register_global_builtin_callable(
        js_string!("__cairn_wasm_call"),
        3,
        NativeFunction::from_fn_ptr(host_wasm_call),
    )?;
    ctx.register_global_builtin_callable(
        js_string!("__cairn_wasm_mem_size"),
        1,
        NativeFunction::from_fn_ptr(host_wasm_mem_size),
    )?;
    ctx.register_global_builtin_callable(
        js_string!("__cairn_wasm_mem_read"),
        3,
        NativeFunction::from_fn_ptr(host_wasm_mem_read),
    )?;
    let _ = Attribute::all();
    ctx.eval(Source::from_bytes(WASM_JS_BOOTSTRAP))?;
    Ok(())
}
