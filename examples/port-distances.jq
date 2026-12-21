# Use with jq -s: ports snapshot first, USGS rows second.
# Search while only ports are indexed. No hazard or impact is inferred.
def feature($id; $lon; $lat; $properties):
  {type:"Feature", id:$id, geometry:{type:"Point",coordinates:[$lon,$lat]},
   properties:$properties};
def ingest($url; $rows):
  {op:"ingest",input:{type:"FeatureCollection",source:$url,features:$rows}};
.[0] as $ports | .[1] as $events |
"https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_month.geojson" as $usgs |
($events | map(select(.magnitude >= 5) | {id,longitude,latitude,magnitude})) as $large |
{
  create:true,
  steps:[
    ingest($ports.source; $ports.ports | map(feature("port:"+.id; .lon; .lat; .))),
    {op:"script",input:(
      "const events = " + ($large|tojson) + ";
       const distances = world.nearby({queries:events.map(e => ({lon:e.longitude,lat:e.latitude}))});
       return events.map((event,i) => ({event, nearest:distances.results[i].hits[0]}));"
    )},
    ingest($usgs; $events | map(feature(.id; .longitude; .latitude;
      . + {observed_at:(.utc|sub("[+]00:00$";"Z")|fromdateiso8601)}))),
    {op:"timeline",input:{time:("2026-12-20T03:35:32Z"|fromdateiso8601)}},
    {op:"volume",input:{id:"epicenter-counts",kind:"node",source:$usgs,cell:0.015,threshold:3}},
    {op:"script",input:"world.globe('earth',{size:1}); world.camera({yaw:2.565,pitch:-0.12,distance:1.22}); world.select('us6000uh6v'); world.patch('us6000uh6v',{color:'#ffaf50',size:5}); return world.measure('us6000uh6v','port:WPI-53230');"}
  ]
}
