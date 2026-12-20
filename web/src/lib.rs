use holorune_core::{Engine, Outputs};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Default)]
pub struct Runtime {
    engine: Engine,
    outputs: Outputs,
}

#[wasm_bindgen]
impl Runtime {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    pub fn load(&mut self, source: &str) -> Result<String, String> {
        let receipt = self.engine.load_str(source)?;
        self.outputs.clear();
        serde_json::to_string(&receipt).map_err(|e| e.to_string())
    }
    pub fn program(&self) -> Result<String, String> {
        self.engine.export()
    }
    pub fn checkpoint(&self) -> Result<String, String> {
        self.engine.checkpoint()
    }
    pub fn patch(&mut self, edit: &str) -> Result<String, String> {
        let edit = holorune_core::parse_unique(edit.as_bytes()).map_err(|e| e.to_string())?;
        let receipt = self.engine.patch(&edit)?;
        self.outputs.clear();
        serde_json::to_string(&receipt).map_err(|e| e.to_string())
    }
    pub fn inspect(&self) -> Result<String, String> {
        Ok(self.engine.inspect()?.to_string())
    }
    pub fn sample(&mut self, time: f64, inputs: &str, advance: bool) -> Result<(), String> {
        let inputs = holorune_core::parse_unique(inputs.as_bytes()).map_err(|e| e.to_string())?;
        self.outputs = if advance {
            self.engine.step(time, &inputs)?
        } else {
            self.engine.frame(time, &inputs)?
        };
        Ok(())
    }
    pub fn take(&mut self, name: &str) -> Result<Vec<f64>, String> {
        self.outputs
            .remove(name)
            .ok_or_else(|| format!("missing output {name}"))
    }
}
