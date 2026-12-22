import * as T from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';

const $ = id => document.getElementById(id);
const canvas = document.querySelector('canvas');
const model = JSON.parse($('model').textContent);
const fmt = n => n.toLocaleString('en-US');
const materials = mesh => [mesh.material].flat();
const triangles = mesh => (mesh.geometry.index ?? mesh.geometry.attributes.position).count / 3;

function worldMesh(entity) {
  const geometry = new T.BufferGeometry();
  const points = entity.points;
  if (entity.terrain) {
    // Weld exact sample matches for smooth lighting; preserve holes and tiny differences.
    const ids = new Map(), positions = [], indices = [];
    for (const point of points) {
      const key = point.join(',');
      if (!ids.has(key)) {
        ids.set(key, ids.size);
        positions.push(...point);
      }
      indices.push(ids.get(key));
    }
    geometry.setIndex(indices);
    geometry.setAttribute('position', new T.Float32BufferAttribute(positions, 3));
  } else {
    geometry.setAttribute('position', new T.Float32BufferAttribute(points.flat(), 3));
  }
  geometry.computeVertexNormals();
  const mesh = new T.Mesh(geometry, new T.MeshStandardMaterial({
    color: entity.color || '#e2dacf', roughness: entity.terrain ? .88 : .38,
    metalness: entity.terrain ? 0 : .28, side: T.DoubleSide
  }));
  mesh.name = entity.label;
  mesh.position.fromArray(entity.position);
  const { points: ignored, ...metadata } = entity;
  mesh.userData = metadata;
  return mesh;
}

function tintTerrain(group) {
  const tiles = group.children.filter(m => m.userData.terrain);
  let min = Infinity, max = -Infinity;
  const vertex = new T.Vector3();
  for (const mesh of tiles) {
    const p = mesh.geometry.attributes.position;
    for (let i = 0; i < p.count; i++) {
      const r = vertex.fromBufferAttribute(p, i).length();
      min = Math.min(min, r);
      max = Math.max(max, r);
    }
  }
  for (const mesh of tiles) {
    const p = mesh.geometry.attributes.position;
    const colors = new T.BufferAttribute(new Float32Array(p.count * 3), 3);
    const low = mesh.material.color.clone().multiplyScalar(.16);
    const high = new T.Color('#f4f0e7');
    const color = new T.Color();
    for (let i = 0; i < p.count; i++) {
      const r = vertex.fromBufferAttribute(p, i).length();
      const t = max > min ? (r - min) / (max - min) : .5;
      color.lerpColors(low, mesh.material.color, Math.min(1, t * 1.6));
      color.lerp(high, T.MathUtils.smoothstep(t, .59, 1));
      colors.setXYZ(i, color.r, color.g, color.b);
    }
    mesh.geometry.setAttribute('color', colors);
    mesh.material.color.setScalar(1);
    mesh.material.vertexColors = true;
  }
}

async function load() {
  if (model.meshes) {
    const group = new T.Group();
    for (const entity of model.meshes) group.add(worldMesh(entity));
    tintTerrain(group);
    return group;
  }
  const manager = new T.LoadingManager();
  manager.setURLModifier(url => {
    if (!/^(blob|data):/.test(url)) throw Error('External resources disabled');
    return url;
  });
  const bytes = Uint8Array.from(atob(model.glb), c => c.charCodeAt(0));
  const { scene } = await new GLTFLoader(manager).parseAsync(bytes.buffer, '');
  scene.traverse(object => {
    if (object.isLight || object.isLine || object.isPoints) object.visible = false;
    if (!object.isMesh) return;
    object.userData = {};
    if (!object.geometry.attributes.normal) object.geometry.computeVertexNormals();
    // Material overrides for inspection must stay local to each primitive.
    object.material = Array.isArray(object.material)
      ? object.material.map(m => m.clone()) : object.material.clone();
  });
  return scene;
}

function lighting(renderer, scene) {
  const generator = new T.PMREMGenerator(renderer);
  const room = new RoomEnvironment();
  scene.environment = generator.fromScene(room, .04).texture;
  scene.environmentIntensity = .36;
  generator.dispose();
  room.dispose();
  const key = new T.DirectionalLight(0xffedda, 3.1);
  key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048);
  Object.assign(key.shadow.camera, { left:-1.2, right:1.2, top:1.2, bottom:-1.2, near:.1, far:8 });
  key.shadow.camera.updateProjectionMatrix();
  key.shadow.normalBias = .002;
  key.shadow.bias = -.00015;
  const floor = new T.Mesh(new T.PlaneGeometry(12, 12), new T.ShadowMaterial({ opacity:.32 }));
  floor.rotation.x = -Math.PI / 2;
  floor.receiveShadow = true;
  scene.add(key, floor);
  return { key, floor };
}

function describe(mesh) {
  if (!mesh) return 'Choose a mesh or click its surface.';
  const { id, status, terrain } = mesh.userData;
  const material = materials(mesh)[0];
  return [
    id, status, `${fmt(triangles(mesh))} triangles`, material.name,
    material.isMeshStandardMaterial && `Roughness ${material.roughness.toFixed(2)} · Metal ${material.metalness.toFixed(2)}`,
    terrain && `Elevation ×${terrain.exaggeration ?? 1}\n${terrain.datum || ''}`
  ].filter(Boolean).join('\n');
}

function inspect(meshes, draw) {
  let selected;
  const originals = new Map();
  const sources = new Set([model.credit]);
  meshes.forEach((mesh, i) => {
    const { id, source, terrain } = mesh.userData;
    sources.add(terrain?.attribution);
    sources.add(source);
    $('pick').add(new Option(mesh.name || id || `Mesh ${i + 1}`, i));
    for (const m of materials(mesh)) originals.set(m, m.emissive?.clone());
  });
  $('sources').textContent = [...sources].filter(Boolean).join('\n\n');
  $('credits').hidden = !$('sources').textContent;
  $('stats').textContent = [
    model.glb ? 'GLB 2.0' : `world/1 · Revision ${model.revision ?? 0}`,
    `${fmt(meshes.length)} ${meshes.length === 1 ? 'mesh' : 'meshes'} · ${fmt(meshes.reduce((n, m) => n + triangles(m), 0))} triangles`
  ].join('\n');
  function select(mesh) {
    if (selected) for (const m of materials(selected)) m.emissive?.copy(originals.get(m));
    selected = mesh;
    if (mesh) for (const m of materials(mesh)) m.emissive?.add(new T.Color('#713617'));
    $('pick').value = mesh ? meshes.indexOf(mesh) : '';
    $('info').textContent = describe(mesh);
    $('focus').disabled = !mesh;
    draw();
  }
  $('pick').onchange = () => select(meshes[$('pick').value]);
  select(model.selected ? meshes.find(m => m.userData.id === model.selected) : undefined);
  return select;
}

function picking(camera, meshes, plane, select) {
  const ray = new T.Raycaster();
  let down;
  canvas.addEventListener('pointerdown', e => { down = new T.Vector2(e.clientX, e.clientY); });
  canvas.addEventListener('click', e => {
    if (!down || down.distanceTo(new T.Vector2(e.clientX, e.clientY)) > 4) return;
    const box = canvas.getBoundingClientRect();
    ray.setFromCamera(new T.Vector2(
      2 * (e.clientX - box.left) / box.width - 1,
      1 - 2 * (e.clientY - box.top) / box.height
    ), camera);
    select(ray.intersectObjects(meshes, false).find(hit => plane.distanceToPoint(hit.point) >= 0)?.object);
  });
}

function bounds(meshes) {
  const box = new T.Box3();
  for (const mesh of meshes) {
    if (mesh.userData.terrain) {
      box.expandByObject(mesh, true);
      continue;
    }
    const source = mesh.isInstancedMesh || mesh.isSkinnedMesh ? mesh : mesh.geometry;
    if (!source.boundingBox) source.computeBoundingBox();
    box.union(source.boundingBox.clone().applyMatrix4(mesh.matrixWorld));
  }
  return box;
}

// Project the actual vertices into camera space once per fit. A sphere around
// the world AABB wastes much of the frame for thin or diagonal surfaces.
function distanceToFit(camera, targets) {
  const y = Math.tan(T.MathUtils.degToRad(camera.fov / 2));
  const x = y * camera.aspect;
  const p = new T.Vector3();
  let distance = 0;
  for (const mesh of targets) {
    if (mesh.isInstancedMesh || mesh.isSkinnedMesh) return 1.06 / Math.sin(Math.atan(Math.min(x, y)));
    const view = new T.Matrix4().makeRotationFromQuaternion(camera.quaternion.clone().invert()).multiply(mesh.matrixWorld);
    const positions = mesh.geometry.attributes.position;
    for (let i = 0; i < positions.count; i++) {
      p.fromBufferAttribute(positions, i).applyMatrix4(view);
      distance = Math.max(distance, p.z + 1.22 * Math.max(Math.abs(p.x) / x, Math.abs(p.y) / y));
    }
  }
  return Math.max(1.1, distance);
}

async function start() {
  $('name').textContent = model.name;
  const renderer = new T.WebGLRenderer({ canvas, antialias:true });
  renderer.setClearColor('#181a1d');
  renderer.toneMapping = T.ACESFilmicToneMapping;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.autoUpdate = false;
  renderer.shadowMap.type = T.PCFShadowMap;
  renderer.localClippingEnabled = true;
  const scene = new T.Scene();
  const camera = new T.PerspectiveCamera(35, 1, .001, 100);
  const controls = new OrbitControls(camera, canvas);
  controls.minDistance = .05;
  controls.maxDistance = 50;
  const { key, floor } = lighting(renderer, scene);
  const frame = new T.Group();
  frame.add(await load());
  scene.add(frame);
  const meshes = [];
  const plane = new T.Plane(new T.Vector3(-1, 0, 0), 1);
  frame.traverseVisible(mesh => {
    if (!mesh.isMesh) return;
    meshes.push(mesh);
    mesh.castShadow = mesh.receiveShadow = true;
    for (const m of materials(mesh)) {
      m.clippingPlanes = [plane];
      m.clipShadows = true;
      m.shadowSide = T.DoubleSide;
    }
  });
  if (!meshes.length) throw Error('No visible meshes');
  const draw = () => renderer.render(scene, camera);
  let span;
  function shade() {
    const azimuth = T.MathUtils.degToRad(+$('sun').value);
    key.position.set(3 * Math.sin(azimuth), 1.95, 3 * Math.cos(azimuth));
    renderer.toneMappingExposure = 2 ** +$('ev').value;
    plane.constant = +$('cut').value ? span * (1 - +$('cut').value / 50) : 1e12;
    renderer.shadowMap.needsUpdate = true;
    draw();
  }
  function fit(targets) {
    frame.position.setScalar(0);
    frame.scale.setScalar(1);
    frame.quaternion.identity();
    frame.updateMatrixWorld(true);
    if (targets.every(m => m.userData.terrain)) {
      // Rotate the local radial direction to Y, keeping east along X.
      const up = bounds(targets).getCenter(new T.Vector3()).sub(targets[0].position).normalize();
      const east = new T.Vector3(up.z, 0, -up.x).normalize();
      if (east.lengthSq()) frame.quaternion.setFromRotationMatrix(
        new T.Matrix4().makeBasis(east, up, east.clone().cross(up)).transpose());
      frame.updateMatrixWorld(true);
    }
    const box = bounds(targets);
    const radius = box.getSize(new T.Vector3()).length() / 2;
    if (!(radius > 0 && Number.isFinite(radius))) throw Error('Empty or invalid bounds');
    frame.scale.setScalar(1 / radius);
    frame.position.copy(box.getCenter(new T.Vector3())).multiplyScalar(-1 / radius);
    floor.position.y = box.min.y / radius + frame.position.y - .035;
    span = box.getSize(new T.Vector3()).x / (2 * radius);
    frame.updateMatrixWorld(true);
    camera.position.set(.56, .77, 1);
    controls.target.setScalar(0);
    camera.lookAt(controls.target);
    camera.position.setLength(distanceToFit(camera, targets));
    controls.update();
    shade();
  }
  function resize() {
    const { clientWidth:w, clientHeight:h } = canvas;
    renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
  }
  resize();
  fit(meshes);
  controls.addEventListener('change', draw);
  const select = inspect(meshes, draw);
  picking(camera, meshes, plane, select);
  $('fit').onclick = () => fit(meshes);
  $('focus').onclick = () => fit([meshes[$('pick').value]]);
  for (const id of ['sun', 'ev', 'cut']) $(id).oninput = shade;
  $('save').onclick = () => {
    draw();
    canvas.toBlob(blob => {
      const a = document.createElement('a');
      a.download = `${model.name}.png`;
      a.href = URL.createObjectURL(blob);
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 10000);
    });
  };
  new ResizeObserver(() => { resize(); draw(); }).observe(canvas.parentElement);
  $('message').textContent = '';
}

start().catch(error => {
  $('message').textContent = `Cannot render: ${error.message}`;
  console.error(error);
});
