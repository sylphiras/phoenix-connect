// A small Phoenix bot: /roll, a button, a form, and a reply to "ping".
// PHOENIX_URL=https://chat.example.com PHOENIX_BOT_TOKEN=... node examples/bot.mjs
import { Client, Embed, OptionType, row, button, modal, textInput, option } from "../src/index.js";

const bot = new Client({ baseUrl: process.env.PHOENIX_URL, token: process.env.PHOENIX_BOT_TOKEN });

bot.command(
  { name: "roll", description: "Roll a die", options: [option(OptionType.Integer, "sides", "How many sides", { min_value: 2, max_value: 1000 })] },
  (i) => {
    const sides = i.option("sides", 6);
    const n = 1 + Math.floor(Math.random() * sides);
    return i.reply({
      embeds: [new Embed().title(`🎲 ${n}`).description(`${i.user.username} rolled a d${sides}`).color("#ff7a00")],
      components: [row(button({ label: "Roll again", customId: `roll:${sides}` }))],
    });
  },
);

bot.component(/^roll:/, (i) => {
  const sides = Number(i.customId.split(":")[1]);
  return i.update({ embeds: [new Embed().title(`🎲 ${1 + Math.floor(Math.random() * sides)}`).color("#ff7a00")] });
});

bot.command({ name: "feedback", description: "Send feedback" }, (i) =>
  i.showModal(modal({ customId: "feedback", title: "Feedback", inputs: [textInput({ customId: "text", label: "What's on your mind?", style: 2 })] })),
);
bot.modal("feedback", (i) => i.reply({ content: `Thanks! You said: ${i.field("text")}`, ephemeral: true }));

bot.on("messageCreate", (m) => {
  if (m.content === "ping" && !m.author.bot) bot.reply(m, "pong");
});

bot.on("ready", async () => {
  await bot.syncCommands();
  console.log(`Logged in as ${bot.user.username} in ${bot.servers.size} servers`);
});
bot.on("error", console.error);

await bot.login();
