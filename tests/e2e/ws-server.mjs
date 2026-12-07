import { WebSocketServer } from "ws";

const wss = new WebSocketServer({ port: Number(process.env.APILITE_WS_PORT ?? 5902), path: "/ws" });
wss.on("connection", (ws) => {
  ws.send(JSON.stringify({ type: "welcome" }));
  ws.on("message", (data) => ws.send(JSON.stringify({ echo: data.toString() })));
});
console.log(`ws echo on ${wss.options.port}/ws`);
