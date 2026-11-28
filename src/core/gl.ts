// WebGL2 合成显示：把引擎复合结果作为纹理绘制到画布

export class GLView {
  private gl: WebGL2RenderingContext;
  private program: WebGLProgram;
  private vao: WebGLVertexArrayObject;
  private tex: WebGLTexture | null = null;
  private texW = 0;
  private texH = 0;
  private uRect: WebGLUniformLocation;
  private uSize: WebGLUniformLocation;
  private uTex: WebGLUniformLocation;
  private uDocPx: WebGLUniformLocation;

  constructor(private canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", {
      alpha: true,
      antialias: false,
      premultipliedAlpha: true,
      depth: false,
      stencil: false,
    }) as WebGL2RenderingContext | null;
    if (!gl) throw new Error("WebGL2 不可用");
    this.gl = gl;

    const vs = gl.createShader(gl.VERTEX_SHADER)!;
    gl.shaderSource(
      vs,
      `#version 300 es
      in vec2 aPos;
      uniform vec2 uRect;   // rect center in clip space
      uniform vec2 uSize;   // rect half-size in clip space
      out vec2 vUV;
      void main() {
        vec2 pos = uRect + aPos * uSize;
        // 纹理第一行 = 图像顶部，而 NDC 上方 y=+1，翻转 V 采样
        vUV = vec2(aPos.x * 0.5 + 0.5, 0.5 - aPos.y * 0.5);
        gl_Position = vec4(pos, 0.0, 1.0);
      }`,
    );
    gl.compileShader(vs);

    const fs = gl.createShader(gl.FRAGMENT_SHADER)!;
    gl.shaderSource(
      fs,
      `#version 300 es
      precision highp float;
      in vec2 vUV;
      uniform sampler2D uTex;
      uniform vec2 uDocPx;   // 文档像素尺寸（棋盘格用）
      out vec4 fragColor;
      void main() {
        vec2 px = vUV * uDocPx;
        float chk = mod(floor(px.x / 8.0) + floor(px.y / 8.0), 2.0);
        vec3 checker = mix(vec3(0.137, 0.141, 0.161), vec3(0.114, 0.118, 0.137), chk);
        vec4 c = texture(uTex, vUV);
        vec3 rgb = mix(checker, c.rgb, c.a); // 透明像素显示棋盘格
        fragColor = vec4(rgb, 1.0);
      }`,
    );
    gl.compileShader(fs);

    this.program = gl.createProgram()!;
    gl.attachShader(this.program, vs);
    gl.attachShader(this.program, fs);
    gl.linkProgram(this.program);
    if (!gl.getProgramParameter(this.program, gl.LINK_STATUS)) {
      throw new Error("shader 链接失败: " + gl.getProgramInfoLog(this.program));
    }

    this.vao = gl.createVertexArray()!;
    gl.bindVertexArray(this.vao);
    const buf = gl.createBuffer()!;
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(this.program, "aPos");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);

    this.uRect = gl.getUniformLocation(this.program, "uRect")!;
    this.uSize = gl.getUniformLocation(this.program, "uSize")!;
    this.uTex = gl.getUniformLocation(this.program, "uTex")!;
    this.uDocPx = gl.getUniformLocation(this.program, "uDocPx")!;

    gl.useProgram(this.program);
    gl.uniform1i(this.uTex, 0);
  }

  resize(w: number, h: number): void {
    this.canvas.width = Math.max(1, Math.round(w));
    this.canvas.height = Math.max(1, Math.round(h));
  }

  /** 上传 RGBA8（非预乘）纹理 */
  upload(rgba: Uint8Array, w: number, h: number): void {
    const gl = this.gl;
    if (!this.tex) {
      this.tex = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, this.tex);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
      gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    } else {
      gl.bindTexture(gl.TEXTURE_2D, this.tex);
    }
    this.texW = w;
    this.texH = h;
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
  }

  /** 把文档矩形（设备像素坐标）绘制到画布 */
  draw(rect: { x: number; y: number; w: number; h: number }): void {
    const gl = this.gl;
    const cw = this.canvas.width;
    const ch = this.canvas.height;
    gl.viewport(0, 0, cw, ch);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    if (!this.tex) return;
    gl.useProgram(this.program);
    gl.bindVertexArray(this.vao);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.tex);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    const cx = ((rect.x + rect.w / 2) / cw) * 2 - 1;
    const cy = 1 - ((rect.y + rect.h / 2) / ch) * 2;
    const hw = rect.w / cw;
    const hh = rect.h / ch;
    gl.uniform2f(this.uRect, cx, cy);
    gl.uniform2f(this.uSize, hw, hh);
    gl.uniform2f(this.uDocPx, this.texW, this.texH);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    gl.disable(gl.BLEND);
  }
}
