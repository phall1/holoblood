// Daily UTC departures. Airport positions are approximate. All services are invented.
export const DAY = 86400;
const rad = Math.PI / 180;
const ports = {
  SEA:["Seattle",-122.3,47.4], SFO:["San Francisco",-122.4,37.6],
  LAX:["Los Angeles",-118.4,33.9], YVR:["Vancouver",-123.2,49.2],
  ORD:["Chicago",-87.9,42], JFK:["New York",-73.8,40.6],
  YYZ:["Toronto",-79.6,43.7], DFW:["Dallas",-97,32.9],
  MEX:["Mexico City",-99.1,19.4], MIA:["Miami",-80.3,25.8],
  LIM:["Lima",-77.1,-12], BOG:["Bogotá",-74.1,4.7],
  GRU:["São Paulo",-46.5,-23.4], EZE:["Buenos Aires",-58.5,-34.8],
  SCL:["Santiago",-70.8,-33.4], HNL:["Honolulu",-157.9,21.3],
  KEF:["Keflavík",-22.6,64], LHR:["London",-.45,51.47],
  MAD:["Madrid",-3.6,40.5], CDG:["Paris",2.55,49], AMS:["Amsterdam",4.76,52.31],
  FRA:["Frankfurt",8.57,50], HEL:["Helsinki",24.96,60.3],
  FCO:["Rome",12.25,41.8], IST:["Istanbul",28.75,41.27],
  CMN:["Casablanca",-7.6,33.4], DSS:["Dakar",-17.1,14.67],
  CAI:["Cairo",31.4,30.1], LOS:["Lagos",3.3,6.6], ADD:["Addis Ababa",38.8,9],
  NBO:["Nairobi",36.93,-1.32], JNB:["Johannesburg",28.25,-26.14],
  CPT:["Cape Town",18.6,-33.97], DXB:["Dubai",55.36,25.25],
  DEL:["Delhi",77.1,28.56], BOM:["Mumbai",72.87,19.09], BKK:["Bangkok",100.75,13.69],
  SIN:["Singapore",103.99,1.36], CGK:["Jakarta",106.65,-6.1],
  HKG:["Hong Kong",113.92,22.31], PEK:["Beijing",116.6,40.08],
  ICN:["Seoul",126.45,37.46], HND:["Tokyo",139.78,35.55],
  PER:["Perth",115.97,-31.94], SYD:["Sydney",151.18,-33.94],
  AKL:["Auckland",174.79,-37.01], NAN:["Nadi",177.44,-17.75]
};

const links = {
  SEA:"YVR JFK ORD HND", YVR:"YYZ ICN LHR", SFO:"HNL ORD JFK MEX HND SIN",
  LAX:"HNL MEX DFW MIA SYD AKL LIM", ORD:"DFW YYZ JFK FRA",
  DFW:"MEX MIA LHR", YYZ:"KEF CDG", JFK:"LHR MAD CDG KEF GRU BOG MIA CMN",
  MIA:"BOG LIM GRU MAD", MEX:"LIM BOG", LIM:"SCL GRU", BOG:"MAD GRU",
  SCL:"EZE GRU AKL", EZE:"GRU MAD", GRU:"JNB LHR LOS",
  HNL:"HND NAN", KEF:"AMS LHR", LHR:"CAI CPT NBO DXB HEL IST MAD",
  MAD:"CMN DSS FCO", CDG:"DSS LOS FRA IST", AMS:"HEL DEL NBO",
  FRA:"JNB DXB HKG", HEL:"HND IST", FCO:"CAI ADD", IST:"DXB DEL PEK",
  CMN:"DSS LOS", DSS:"LOS", LOS:"ADD JNB", CAI:"DXB NBO ADD",
  ADD:"JNB BOM DXB", NBO:"JNB DXB", JNB:"CPT PER SYD",
  DXB:"DEL BOM SIN BKK PER", DEL:"BOM BKK HKG", BOM:"SIN",
  BKK:"SIN HKG PEK", SIN:"HND SYD PER CGK HKG", HKG:"SYD HND PEK",
  PEK:"ICN", ICN:"HND", CGK:"PER SYD", PER:"SYD", SYD:"AKL NAN", NAN:"AKL"
};

function airport(code) {
  const [city, lon, lat] = ports[code];
  const c = Math.cos(lat * rad);
  return {code, city, lon, lat, xyz:[c*Math.cos(lon*rad), c*Math.sin(lon*rad), Math.sin(lat*rad)]};
}

function leg(from, to) {
  const a = airport(from), b = airport(to);
  const angle = Math.acos(a.xyz.reduce((sum,v,i) => sum + v*b.xyz[i], 0));
  return {a, b, angle, km:Math.round(6371 * angle)};
}

export function schedule(seed = 42) {
  const random = () => ((seed = (Math.imul(1664525,seed)+1013904223) >>> 0) / 2**32);
  const flights = [];
  for (const [from, destinations] of Object.entries(links)) {
    for (const to of destinations.split(" ")) {
      for (const route of [leg(from,to),leg(to,from)]) {
        const count = route.km < 4000 ? 7 : 3;
        const offset = random();
        for (let n=0; n<count; n++) {
          const duration = Math.round(3600 * (.32 + route.km / (790+100*random())));
          const departure = Math.floor((n+offset) * DAY / count);
          flights.push({...route, id:`HR${1000+flights.length}`, departure, duration});
        }
      }
    }
  }
  return flights;
}

// The host supplies UTC seconds. No browser clock or route knowledge in the engine.
// Spherical interpolation: P = (sin((1-t)θ) A + sin(tθ) B) / sin(θ).
export function flightProgram(flights) {
  const nodes = {clock:{op:"time"}, day:{op:"const",value:DAY}, deg:{op:"const",value:1/rad}};
  const data = (id, get) => nodes[id] = {op:"data",values:flights.map(get)};
  const op = (id, kind, ...args) => nodes[id] = {op:kind,args};
  data("start", f=>f.departure);
  data("duration", f=>f.duration);
  data("angle", f=>f.angle);
  op("elapsed","sub","clock","start");
  op("age","mod","elapsed","day");
  op("airborne","lt","age","duration");
  op("fraction","div","age","duration");
  op("travel","mul","angle","fraction");
  op("remaining","sub","angle","travel");
  op("origin","sin","remaining");
  op("destination","sin","travel");
  // The common positive denominator cancels in atan2.
  for (const [i,k] of ["x","y","z"].entries()) {
    data(`a${k}`, f=>f.a.xyz[i]);
    data(`b${k}`, f=>f.b.xyz[i]);
    op(`from${k}`,"mul",`a${k}`,"origin");
    op(`to${k}`,"mul",`b${k}`,"destination");
    op(k,"add",`from${k}`,`to${k}`);
  }
  op("xx","mul","x","x");
  op("yy","mul","y","y");
  op("sum","add","xx","yy");
  op("horizontal","sqrt","sum");
  op("lambda","atan2","y","x");
  op("phi","atan2","z","horizontal");
  op("longitude","mul","lambda","deg");
  op("latitude","mul","phi","deg");
  return {version:1,size:flights.length,nodes,outputs:{
    lon:"longitude",lat:"latitude",active:"airborne",progress:"fraction"
  }};
}

// Both clocks address the same immutable schedule. A telemetry adapter can
// supply these same four columns in schedule order without owning the viewer.
export function flightFeed(runtime, flights) {
  runtime.load(flightProgram(flights));
  let last, columns;
  return {
    sample(seconds) {
      if (seconds!==last) {
        columns=runtime.frame(seconds%DAY);
        last=seconds;
      }
      return columns;
    },
    exportText:()=>runtime.exportText()
  };
}

// A feed provides a timestamp, independently of the trajectory program.
export function timeline(now, speed = 1800) {
  let anchor = now(), start = anchor - DAY, cursor = start + DAY/4;
  let playing = true, live = false;
  function read() {
    const edge = now();
    if (!live && playing) cursor += Math.max(0,edge-anchor)*speed;
    anchor = edge;
    if (live || (playing && cursor >= edge)) {
      live = playing = true;
      cursor = edge;
      start = edge - DAY;
    }
    return {time:cursor, start, edge, live, playing, speed};
  }
  return {
    read,
    seek(seconds) {
      const edge = now();
      cursor = Math.max(start,Math.min(seconds,edge));
      anchor = edge;
      live = playing = false;
    },
    toggle() {
      read();
      live = false;
      playing = !playing;
    },
    replay() { anchor=now(); start=anchor-DAY; cursor=start; live=false; playing=true; },
    follow() { live=true; read(); },
    rate(value) { read(); speed=value; }
  };
}
