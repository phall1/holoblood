// The host places controls; the program below samples all links in one frame.
const anchors = {
  sweep:[49,24], u:[159,24], lobes:[267,24], speed:[425,24],
  angle:[94,85], wave:[267,85], advance:[425,85],
  east:[45,148], north:[143,148], drift:[267,148], phase:[393,148],
  offset:[267,204], z:[267,259], base:[393,259],
  radius:[267,315], x:[45,372], y:[143,372]
};
const steps=32;

export function dependencies({nodes,next}) {
  const edges=[];
  for (const [to,node] of Object.entries(nodes)) {
    for (const from of node.args ?? []) edges.push({from,to});
    if (node.op==="state") edges.push({from:next[node.name],to,delay:true});
  }
  return edges;
}

export function wiring(edges) {
  const nodes={
    i:{op:"index"}, length:{op:"const",value:steps+1}, end:{op:"const",value:steps},
    local:{op:"mod",args:["i","length"]}, t:{op:"div",args:["local","end"]}
  };
  function data(id,read) {
    const values=edges.flatMap(edge=>Array(steps+1).fill(read(edge)));
    nodes[id]={op:"data",values};
  }
  data("left",e=>anchors[e.from][0]+(e.delay?19:0));
  data("right",e=>anchors[e.to][0]+(e.delay?30:0));
  data("start",e=>anchors[e.from][1]);
  data("finish",e=>anchors[e.to][1]);
  data("bend",e=>e.delay?475:(anchors[e.from][0]+anchors[e.to][0])/2);
  const mix=(id,a,b)=>nodes[id]={op:"mix",args:[a,b,"t"]};
  mix("entry","left","bend");
  mix("exit","bend","right");
  mix("x","entry","exit");
  mix("mid","start","finish");
  mix("rise","start","mid");
  mix("fall","mid","finish");
  mix("y","rise","fall");
  nodes.z={op:"const",value:0};
  return {version:1,size:edges.length*(steps+1),nodes,outputs:{x:"x",y:"y",z:"z"}};
}

export function diagram(root,program,engine,select) {
  const edges=dependencies(program);
  engine.load(wiring(edges));
  const {x,y}=engine.frame(0);
  const svg=root.querySelector("svg");
  const paths=edges.map(({delay},i)=>{
    const line=document.createElementNS(svg.namespaceURI,"polyline");
    const points=[];
    for(let j=i*(steps+1);j<(i+1)*(steps+1);j++) points.push(`${x[j]},${y[j]}`);
    line.setAttribute("points",points.join(" "));
    if (delay) line.setAttribute("stroke-dasharray","4 5");
    svg.append(line);
    return line;
  });
  const buttons={};
  for (const [id,[px,py]] of Object.entries(anchors)) {
    const button=document.createElement("button");
    button.style.left=`${px/480*100}%`;
    button.style.top=`${py/396*100}%`;
    button.onclick=()=>select(id);
    root.append(button);
    buttons[id]=button;
  }
  return (program,changes,selected)=>{
    for (const [id,button] of Object.entries(buttons)) {
      const node=program.nodes[id];
      button.textContent=["lobes","base"].includes(id) ? `${id} ${node.value}` : id;
      button.dataset.diff=changes[id];
      button.setAttribute("aria-pressed",id===selected);
      button.title=`${id} · ${node.op} · ${changes[id]}`;
    }
    paths.forEach((line,i)=>{
      const {from,to}=edges[i];
      line.classList.toggle("hot",changes[from]!=="unchanged");
      line.classList.toggle("direct",to===selected || from===selected);
    });
  };
}

export function compare(before,after) {
  const changes={};
  for (const [id,address] of Object.entries(after.info.definitions)) {
    if (address===before.info.definitions[id]) changes[id]="unchanged";
    else if (before.program.nodes[id].value!==after.program.nodes[id].value) changes[id]="edited";
    else changes[id]="downstream";
  }
  return changes;
}
