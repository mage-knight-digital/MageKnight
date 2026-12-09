use candle_core::{Device, Result, Tensor, Var};
use candle_nn::ops::{log_softmax, softmax};
use std::time::Instant;

const B: usize = 3;
const E: usize = 3;
const A: usize = 3;
const D: usize = 4;

fn fixture(
    device: &Device,
    perturb_padding: bool,
) -> Result<(Tensor, Tensor, Tensor, Tensor, Tensor)> {
    let entity_counts = [2, 1, 0];
    let action_counts = [3, 2, 1];
    let entities: Vec<f32> = (0..B * E * D)
        .map(|i| {
            let padded = i / D % E >= entity_counts[i / (E * D)];
            ((i as i32 % 11) - 5) as f32 * 0.1 + if perturb_padding && padded { 10.0 } else { 0.0 }
        })
        .collect();
    let actions: Vec<f32> = (0..B * A * D)
        .map(|i| ((i as i32 % 7) - 3) as f32 * 0.12)
        .collect();
    // Position zero is made safe for the empty third pool. Its output is zeroed.
    let key_mask: Vec<f32> = (0..B * E)
        .map(|i| {
            if i % E < entity_counts[i / E].max(1) {
                0.0
            } else {
                -10000.0
            }
        })
        .collect();
    let entity_mask: Vec<f32> = (0..B * E)
        .map(|i| {
            if i % E < entity_counts[i / E] {
                1.0
            } else {
                0.0
            }
        })
        .collect();
    let action_mask: Vec<f32> = (0..B * A)
        .map(|i| {
            if i % A < action_counts[i / A] {
                0.0
            } else {
                -10000.0
            }
        })
        .collect();
    Ok((
        Tensor::from_vec(entities, (B, E, D), device)?,
        Tensor::from_vec(actions, (B, A, D), device)?,
        Tensor::from_vec(key_mask, (B, E), device)?,
        Tensor::from_vec(entity_mask, (B, E), device)?,
        Tensor::from_vec(action_mask, (B, A), device)?,
    ))
}

fn forward(w: &Tensor, device: &Device, perturb_padding: bool) -> Result<(Tensor, Tensor)> {
    let (entities, actions, key_mask, entity_mask, action_mask) = fixture(device, perturb_padding)?;
    let weights = w.unsqueeze(0)?.broadcast_as((B, D, D))?.contiguous()?;
    let encoded = entities.matmul(&weights)?;
    let self_scores = (encoded.matmul(&encoded.transpose(1, 2)?.contiguous()?)? / 2.0)?
        .broadcast_add(&key_mask.unsqueeze(1)?)?;
    let self_values = softmax(&self_scores, 2)?
        .matmul(&encoded)?
        .broadcast_mul(&entity_mask.unsqueeze(2)?)?;
    let queries = actions.matmul(&weights)?;
    let cross_scores = (queries.matmul(&self_values.transpose(1, 2)?.contiguous()?)? / 2.0)?
        .broadcast_add(&key_mask.unsqueeze(1)?)?;
    let context = softmax(&cross_scores, 2)?.matmul(&self_values)?;
    let logits = (queries.mul(&context)?.sum(2)? / 2.0)?.add(&action_mask)?;
    let values = (self_values.sum(1)?.sum(1)? / 8.0)?;
    Ok((logits, values))
}

fn loss(w: &Tensor, device: &Device) -> Result<(Tensor, Tensor, Tensor)> {
    let (logits, values) = forward(w, device, false)?;
    let logp = log_softmax(&logits, 1)?;
    let selected = Tensor::new(&[[1u32], [0], [0]], device)?;
    let chosen = logp.gather(&selected, 1)?.squeeze(1)?;
    let old = Tensor::new(&[-1.0f32, -0.5, 0.0], device)?;
    let advantages = Tensor::new(&[0.7f32, -0.4, 0.2], device)?;
    let targets = Tensor::new(&[0.3f32, -0.2, 0.1], device)?;
    let ratios = chosen.sub(&old)?.exp()?;
    let policy = ratios
        .mul(&advantages)?
        .minimum(&ratios.clamp(0.8, 1.2)?.mul(&advantages)?)?
        .mean_all()?
        .neg()?;
    let critic = values.sub(&targets)?.sqr()?.mean_all()?;
    let entropy = logp.exp()?.mul(&logp)?.sum(1)?.mean_all()?.neg()?;
    let total = policy.add(&(critic * 0.5)?)?.sub(&(entropy * 0.01)?)?;
    Ok((logits, values, total))
}

fn main() -> Result<()> {
    let device = if std::env::args().nth(2).as_deref() == Some("metal") {
        Device::new_metal(0)?
    } else {
        Device::Cpu
    };
    let initial: Vec<f32> = (0..D * D)
        .map(|i| {
            if i / D == i % D {
                0.7
            } else {
                (i as f32 - 7.0) * 0.015
            }
        })
        .collect();
    let w = Var::from_vec(initial, (D, D), &device)?;
    let (logits, values, objective) = loss(w.as_tensor(), &device)?;
    let (perturbed_logits, perturbed_values) = forward(w.as_tensor(), &device, true)?;
    let logits_error = logits
        .sub(&perturbed_logits)?
        .abs()?
        .max_all()?
        .to_scalar::<f32>()?;
    let values_error = values
        .sub(&perturbed_values)?
        .abs()?
        .max_all()?
        .to_scalar::<f32>()?;
    assert!(
        logits_error < 1e-5 && values_error < 1e-5,
        "padding changed model outputs"
    );
    let grads = objective.backward()?;
    let gradient = grads
        .get(w.as_tensor())
        .expect("weight gradient")
        .flatten_all()?
        .to_vec1::<f32>()?;
    assert!(gradient.iter().all(|v| v.is_finite()) && gradient.iter().any(|v| v.abs() > 1e-8));
    let iterations: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1000);
    for _ in 0..20 {
        let (_, _, l) = loss(w.as_tensor(), &device)?;
        std::hint::black_box(l.backward()?);
    }
    device.synchronize()?;
    let start = Instant::now();
    for _ in 0..iterations {
        let (_, _, l) = loss(w.as_tensor(), &device)?;
        std::hint::black_box(l.backward()?);
    }
    device.synchronize()?;
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "{}",
        serde_json::json!({"logits":logits.flatten_all()?.to_vec1::<f32>()?, "values":values.to_vec1::<f32>()?, "loss":objective.to_scalar::<f32>()?, "gradient":gradient, "iterations":iterations, "seconds":elapsed})
    );
    Ok(())
}
