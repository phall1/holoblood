export const collection = features => ({type:'FeatureCollection',features});
export const feature = (coordinates,properties,type='Point') => ({
  type:'Feature',geometry:{type,coordinates},properties,
});
const geo = data => ({type:'geojson',data});
const zoom = (...steps) => ['interpolate',['linear'],['zoom'],...steps];
const get = key => ['get',key];
const orange = '#ff9955';
const water = '#13232e';
const labels = {
  'text-field':get('name'),'text-font':['Arial'],'text-size':zoom(2,11,9,14),
  'text-letter-spacing':0.06,'text-padding':7,
};
const ink = {'text-color':'#d3d5cf','text-halo-color':'#18232a','text-halo-width':1.6};

function streets(sources,layers,tiles,buildings) {
  sources.osm = {type:'vector',tiles:[tiles],maxzoom:14,
    attribution:'<a href="https://openfreemap.org/">OpenFreeMap</a> © <a href="https://openmaptiles.org/">OpenMapTiles</a> © <a href="https://www.openstreetmap.org/copyright">OpenStreetMap contributors</a>'};
  const vector = (id,kind,type,paint,extra={}) =>
    layers.push({id,type,source:'osm','source-layer':kind,paint,...extra});
  vector('land','landcover','fill',{'fill-color':'#344e43','fill-opacity':0.55});
  vector('urban','landuse','fill',{'fill-color':'#43464a','fill-opacity':0.6});
  vector('sea','water','fill',{'fill-color':water});
  vector('rivers','waterway','line',{'line-color':water,'line-width':zoom(8,1,16,5)});
  vector('roads','transportation','line',{
    'line-color':['match',get('class'),['motorway','trunk','primary'],'#c49873','#72787a'],
    'line-width':zoom(6,0.3,13,1.6,18,9),
  });
  vector('footprints','building','fill',{'fill-color':'#60676b'},{minzoom:13});
  if (buildings) vector('blocks','building','fill-extrusion',{
    'fill-extrusion-color':'#99958b','fill-extrusion-opacity':0.92,
    'fill-extrusion-height':['coalesce',get('render_height'),0],
    'fill-extrusion-base':['coalesce',get('render_min_height'),0],
  },{minzoom:14,filter:['!=',get('hide_3d'),true]});
  vector('road names','transportation_name','symbol',ink,{minzoom:13,
    layout:{...labels,'symbol-placement':'line','text-size':11}});
  vector('localities','place','symbol',ink,{minzoom:6,layout:{...labels,
    'symbol-sort-key':['coalesce',get('rank'),99]}});
}

export function style(places,{tiles,imagery,terrain,buildings}) {
  const sources = {
    countries:{...geo(new URL('countries',location.href).href),attribution:'Natural Earth'},
    places:geo(places), fixed:geo(collection([])), points:geo(collection([])), tracks:geo(collection([])),
    focus:geo(collection([])),
  };
  const layers = [
    {id:'ocean',type:'background',paint:{'background-color':tiles ? '#303b3d' : water}},
    {id:'continents',type:'fill',source:'countries',paint:{'fill-color':'#303b3d'}},
    {id:'borders',type:'line',source:'countries',paint:{'line-color':'#637274','line-width':0.8}},
  ];
  if (tiles) streets(sources,layers,tiles,buildings);
  if (imagery) {
    sources.nasa = {type:'raster',tileSize:256,maxzoom:8,attribution:'NASA EOSDIS GIBS · Blue Marble',
      tiles:['https://gibs.earthdata.nasa.gov/wmts/epsg3857/best/BlueMarble_ShadedRelief_Bathymetry/default/GoogleMapsCompatible_Level8/{z}/{y}/{x}.jpeg']};
    layers.push({id:'marble',type:'raster',source:'nasa',paint:{'raster-brightness-max':0.72}});
  }
  if (terrain) {
    sources.dem = {type:'raster-dem',encoding:'terrarium',tileSize:256,maxzoom:14,
      tiles:['https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png'],
      attribution:'<a href="credits" target="_blank" rel="noopener">Terrain: Mapzen &amp; contributors</a>'};
  }
  layers.push(
    {id:'cities',type:'symbol',source:'places',maxzoom:tiles ? 6 : 24,
      filter:['<=',get('rank'),['zoom']],layout:{...labels,'symbol-sort-key':get('rank')},paint:ink},
    {id:'history',type:'line',source:'tracks',paint:{
      'line-color':get('color'),'line-width':2,'line-opacity':0.8}},
    ...['fixed','points'].map(source => ({id:source,type:'circle',source,paint:{
      'circle-color':get('color'),'circle-stroke-color':'#101b22','circle-stroke-width':1,
      'circle-radius':zoom(1,2,7,4,15,7),'circle-opacity':0.93}})),
    {id:'halo',type:'circle',source:'focus',paint:{'circle-radius':13,
      'circle-color':orange,'circle-opacity':0.15,'circle-stroke-width':2,'circle-stroke-color':orange}},
    {id:'pin',type:'circle',source:'focus',paint:{'circle-radius':5,'circle-color':orange}},
    {id:'tag',type:'symbol',source:'focus',layout:{...labels,'text-allow-overlap':true,
      'text-offset':[0,-2],'text-size':13},paint:{...ink,'text-color':orange}},
  );
  return {version:8,sources,layers,projection:{type:'globe'},
    ...(terrain && {terrain:{source:'dem',exaggeration:1}}),
    sky:{'sky-color':'#10171f','horizon-color':'#889ba6','sky-horizon-blend':0.2,
      'atmosphere-blend':zoom(0,0.65,5,0)}};
}
