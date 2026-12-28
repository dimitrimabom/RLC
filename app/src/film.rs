//! Les images de VLC sous Linux. VLC donne ses trois plans (clarté et couleurs) tels quels ; c'est la carte graphique
//! qui les change en couleurs, directement à la taille affichée. Le processeur ne fait que les copier.
use glow::HasContext;
use slint::{BorrowedOpenGLTextureBuilder, GraphicsAPI, Image, RenderingState};
use std::sync::Mutex;

/// Une image : les trois plans à la suite. `pitch` et `lines` sont les tailles rangées, `size` ce qu'on en voit.
#[derive(Default)]
pub struct Film { pub data: Vec<u8>, pub pitch: usize, pub lines: usize, pub size: (u32, u32), pub full: bool }
impl Film {
    pub fn length(pitch: usize, lines: usize) -> usize { pitch * lines + 2 * (pitch / 2) * (lines / 2) }
    /// Début de chaque plan.
    pub fn at(&self) -> [usize; 3] { let y = self.pitch * self.lines; [0, y, y + (self.pitch / 2) * (self.lines / 2)] }
}
static NEXT: Mutex<Option<Film>> = Mutex::new(None);
static SPARE: Mutex<Vec<Film>> = Mutex::new(vec![]);
/// Une place libre, déjà servie si possible : en réclamer une neuve à chaque image coûterait plus que l'image.
pub fn blank() -> Film { SPARE.lock().unwrap().pop().unwrap_or_default() }
pub fn back(f: Film) { let mut s = SPARE.lock().unwrap(); if s.len() < 3 { s.push(f) } }
pub fn give(f: Film) { let old = NEXT.lock().unwrap().replace(f); if let Some(f) = old { back(f) } }
pub fn drop_all() { NEXT.lock().unwrap().take(); SPARE.lock().unwrap().clear() }

const VERTEX: &str = "#version 100\nattribute vec2 p; varying vec2 t; void main() { t = p; gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0); }";
// quatre lectures par point : une grande image reste nette une fois réduite
const FRAGMENT: &str = "
precision highp float; varying vec2 t; uniform sampler2D y, u, v; uniform vec2 seen, near; uniform vec4 k; uniform vec2 range;
#ifdef PLAIN
float one(sampler2D s, vec2 c) { return texture2D(s, c).r; }
#else
float one(sampler2D s, vec2 c) { return (texture2D(s, c + near).r + texture2D(s, c - near).r + texture2D(s, c + vec2(near.x, -near.y)).r + texture2D(s, c + vec2(-near.x, near.y)).r) * 0.25; }
#endif
void main() {
    vec2 c = t * seen;
    float l = (one(y, c) - range.x) * range.y; float b = texture2D(u, c).r - 0.50196; float r = texture2D(v, c).r - 0.50196;
    gl_FragColor = vec4(clamp(vec3(l + k.x * r, l - k.y * b - k.z * r, l + k.w * b), 0.0, 1.0), 1.0);
}";

struct Ready { gl: glow::Context, program: glow::Program, vbo: glow::Buffer, vao: Option<glow::VertexArray>, planes: [glow::Texture; 3], target: glow::Framebuffer, out: glow::Texture, old_gl: bool }
/// Le peintre : vit avec la fenêtre, sur le fil de l'interface.
#[derive(Default)]
pub struct Painter { ready: Option<Ready>, held: (usize, usize), now: Option<((u32, u32), (usize, usize), bool)>, size: (u32, u32), count: (u32, u32) }

impl Painter {
    /// À appeler avant chaque dessin de la fenêtre. `room` : place de l'image à l'écran, en pixels.
    /// Renvoie l'image à montrer si elle a changé de taille ; sinon la même se remplit toute seule.
    pub fn step(&mut self, state: RenderingState, api: &GraphicsAPI, room: (u32, u32)) -> Option<Image> {
        match state {
            RenderingState::RenderingSetup => { if let GraphicsAPI::NativeOpenGL { get_proc_address } = api { self.ready = unsafe { Ready::new(glow::Context::from_loader_function_cstr(|s| get_proc_address(s))) }.map_err(|e| eprintln!("RLC : {e}")).ok(); self.held = (0, 0); self.size = (0, 0) } None }
            RenderingState::RenderingTeardown => { self.ready = None; None }
            RenderingState::BeforeRendering => {
                let r = self.ready.as_ref()?;
                let new = NEXT.lock().unwrap().take();
                let fresh = new.is_some();
                self.count = (self.count.0 + 1, self.count.1 + fresh as u32);
                if self.count.0 % 100 == 0 && std::env::var_os("RLC_TIME").is_some() { println!("dessins {} images {}", self.count.0, self.count.1) }
                if let Some(f) = new { unsafe { r.load(&f, self.held != (f.pitch, f.lines)) } self.held = (f.pitch, f.lines); self.now = Some((f.size, self.held, f.full)); back(f) }
                let (seen, held, full) = self.now?;
                // jamais plus grand que la source, ni que la place à l'écran (l'image peut la déborder d'un côté)
                let z = (room.0 as f64 / seen.0 as f64).max(room.1 as f64 / seen.1 as f64).min(1.0);
                let size = (((seen.0 as f64 * z).round() as u32).max(2), ((seen.1 as f64 * z).round() as u32).max(2));
                if !fresh && size == self.size { return None }
                let grown = size != self.size;
                unsafe { r.paint(seen, held, full, size, grown) }
                self.size = size;
                // `lookup` compare numéro et taille : même image tant que la taille ne bouge pas
                grown.then(|| unsafe { BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(r.out.0, size.into()).build() })
            }
            _ => None,
        }
    }
    /// Plus de vidéo : la suivante repart de zéro.
    pub fn clear(&mut self) { self.now = None; self.size = (0, 0) }
}

impl Ready {
    unsafe fn new(gl: glow::Context) -> Result<Ready, String> {
        let program = gl.create_program()?;
        // sans carte graphique, chaque lecture compte : une seule par point
        let name = gl.get_parameter_string(glow::RENDERER).to_lowercase();
        let slow = ["llvmpipe", "softpipe", "swrast", "swiftshader"].iter().any(|n| name.contains(n));
        if std::env::var_os("RLC_TIME").is_some() { println!("dessin : {name}") }
        let fragment = format!("#version 100\n{}{FRAGMENT}", if slow { "#define PLAIN\n" } else { "" });
        for (kind, text) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, &*fragment)] {
            let s = gl.create_shader(kind)?;
            gl.shader_source(s, text);
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) { return Err(gl.get_shader_info_log(s)) }
            gl.attach_shader(program, s);
            gl.delete_shader(s);
        }
        gl.bind_attrib_location(program, 0, "p");
        gl.link_program(program);
        if !gl.get_program_link_status(program) { return Err(gl.get_program_info_log(program)) }
        let old_gl = gl.version().is_embedded && gl.version().major < 3;
        let was = gl.get_parameter_buffer(glow::ARRAY_BUFFER_BINDING);
        let vbo = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
        let corners: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, std::slice::from_raw_parts(corners.as_ptr() as *const u8, 32), glow::STATIC_DRAW);
        gl.bind_buffer(glow::ARRAY_BUFFER, was);
        let vao = if old_gl { None } else { gl.create_vertex_array().ok() };
        let tex = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
        let made = |gl: &glow::Context| -> Result<glow::Texture, String> {
            let t = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] { gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32) }
            Ok(t)
        };
        let planes = [made(&gl)?, made(&gl)?, made(&gl)?];
        let out = made(&gl)?;
        gl.bind_texture(glow::TEXTURE_2D, tex);
        let target = gl.create_framebuffer()?;
        Ok(Ready { program, vbo, vao, planes, target, out, old_gl, gl })
    }
    /// Envoie les trois plans à la carte graphique.
    unsafe fn load(&self, f: &Film, new: bool) {
        let gl = &self.gl;
        let (unit, at) = (gl.get_parameter_i32(glow::ACTIVE_TEXTURE), f.at());
        gl.active_texture(glow::TEXTURE0);
        let was = gl.get_parameter_texture(glow::TEXTURE_BINDING_2D);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        if !self.old_gl { for k in [glow::UNPACK_ROW_LENGTH, glow::UNPACK_SKIP_PIXELS, glow::UNPACK_SKIP_ROWS] { gl.pixel_store_i32(k, 0) } }
        let (inside, format) = if self.old_gl { (glow::LUMINANCE, glow::LUMINANCE) } else { (glow::R8, glow::RED) };
        for i in 0..3 {
            let (w, h) = if i == 0 { (f.pitch, f.lines) } else { (f.pitch / 2, f.lines / 2) };
            let px = glow::PixelUnpackData::Slice(Some(&f.data[at[i]..at[i] + w * h]));
            gl.bind_texture(glow::TEXTURE_2D, Some(self.planes[i]));
            if new { gl.tex_image_2d(glow::TEXTURE_2D, 0, inside as i32, w as i32, h as i32, 0, format, glow::UNSIGNED_BYTE, px) } else { gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, format, glow::UNSIGNED_BYTE, px) }
        }
        gl.bind_texture(glow::TEXTURE_2D, was);
        gl.active_texture(unit as u32);
    }
    /// Passe des plans aux couleurs, dans `out`. Tout ce qui est touché est remis en place : l'interface dessine juste après.
    unsafe fn paint(&self, seen: (u32, u32), held: (usize, usize), full: bool, size: (u32, u32), grown: bool) {
        let gl = &self.gl;
        let unit = gl.get_parameter_i32(glow::ACTIVE_TEXTURE);
        let (fbo, program, vbo) = (gl.get_parameter_framebuffer(glow::FRAMEBUFFER_BINDING), gl.get_parameter_program(glow::CURRENT_PROGRAM), gl.get_parameter_buffer(glow::ARRAY_BUFFER_BINDING));
        let vao = if self.old_gl { None } else { gl.get_parameter_vertex_array(glow::VERTEX_ARRAY_BINDING) };
        let mut view = [0; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut view);
        let on = [glow::BLEND, glow::SCISSOR_TEST, glow::STENCIL_TEST, glow::CULL_FACE, glow::DEPTH_TEST].map(|k| (k, gl.is_enabled(k)));
        for (k, _) in on { gl.disable(k) }
        gl.color_mask(true, true, true, true);
        let was = [0u32, 1, 2].map(|i| { gl.active_texture(glow::TEXTURE0 + i); gl.get_parameter_texture(glow::TEXTURE_BINDING_2D) });
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.target));
        if grown {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.out));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA as i32, size.0 as i32, size.1 as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.out), 0);
        }
        gl.viewport(0, 0, size.0 as i32, size.1 as i32);
        gl.use_program(Some(self.program));
        for (i, n) in ["y", "u", "v"].iter().enumerate() { gl.active_texture(glow::TEXTURE0 + i as u32); gl.bind_texture(glow::TEXTURE_2D, Some(self.planes[i])); gl.uniform_1_i32(gl.get_uniform_location(self.program, n).as_ref(), i as i32) }
        let at = |n: &str| gl.get_uniform_location(self.program, n);
        let (sx, sy) = (seen.0 as f32 / held.0 as f32, seen.1 as f32 / held.1 as f32);
        gl.uniform_2_f32(at("seen").as_ref(), sx, sy);
        let small = seen.0 > size.0;
        gl.uniform_2_f32(at("near").as_ref(), if small { sx / size.0 as f32 * 0.25 } else { 0.0 }, if small { sy / size.1 as f32 * 0.25 } else { 0.0 });
        // au-delà de la définition d'un DVD, les vidéos suivent la norme HD ; `full` : noir à 0 et blanc à 255
        let hd = seen.1 > 576 || seen.0 > 1024;
        let k = if hd { [1.5748, 0.1873, 0.4681, 1.8556] } else { [1.402, 0.3441, 0.7141, 1.772] }.map(|v: f32| if full { v } else { v * 255.0 / 224.0 });
        gl.uniform_4_f32(at("k").as_ref(), k[0], k[1], k[2], k[3]);
        if full { gl.uniform_2_f32(at("range").as_ref(), 0.0, 1.0) } else { gl.uniform_2_f32(at("range").as_ref(), 16.0 / 255.0, 255.0 / 219.0) }
        if self.vao.is_some() { gl.bind_vertex_array(self.vao) }
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        if !self.old_gl { gl.bind_vertex_array(vao) }
        gl.bind_buffer(glow::ARRAY_BUFFER, vbo);
        gl.use_program(program);
        for (i, t) in was.into_iter().enumerate().rev() { gl.active_texture(glow::TEXTURE0 + i as u32); gl.bind_texture(glow::TEXTURE_2D, t) }
        gl.active_texture(unit as u32);
        for (k, v) in on { if v { gl.enable(k) } }
        gl.viewport(view[0], view[1], view[2], view[3]);
        gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
    }
}
