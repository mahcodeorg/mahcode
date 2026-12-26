import alpaca from '../assets/bots/alpaca.webp';
import amberIndustrial from '../assets/bots/amber-industrial.webp';
import arcticFox from '../assets/bots/arctic-fox.webp';
import axolotl from '../assets/bots/axolotl.webp';
import babyDragon from '../assets/bots/baby-dragon.webp';
import capybara from '../assets/bots/capybara.webp';
import cassetteBot from '../assets/bots/cassette-bot.webp';
import chameleon from '../assets/bots/chameleon.webp';
import coralCat from '../assets/bots/coral-cat.webp';
import fruitBat from '../assets/bots/fruit-bat.webp';
import koala from '../assets/bots/koala.webp';
import lavenderAntenna from '../assets/bots/lavender-antenna.webp';
import midnightOwl from '../assets/bots/midnight-owl.webp';
import mintCube from '../assets/bots/mint-cube.webp';
import mossBot from '../assets/bots/moss-bot.webp';
import otter from '../assets/bots/otter.webp';
import redPanda from '../assets/bots/red-panda.webp';
import retroGameboy from '../assets/bots/retro-gameboy.webp';
import sakuraBot from '../assets/bots/sakura-bot.webp';
import seaTurtle from '../assets/bots/sea-turtle.webp';
import shiba from '../assets/bots/shiba.webp';
import tabbyKitten from '../assets/bots/tabby-kitten.webp';
import tealAstronaut from '../assets/bots/teal-astronaut.webp';
import toucan from '../assets/bots/toucan.webp';

export type BotMood = 'idle' | 'thinking' | 'happy' | 'question' | 'sleepy';

export interface Bot {
  name: string;
  src: string;
  mood: BotMood;
}

export const BOT_GALLERY: Bot[] = [
  { name: 'Arctic Fox', src: arcticFox, mood: 'idle' },
  { name: 'Red Panda', src: redPanda, mood: 'idle' },
  { name: 'Tabby Kitten', src: tabbyKitten, mood: 'thinking' },
  { name: 'Capybara', src: capybara, mood: 'idle' },
  { name: 'Shiba', src: shiba, mood: 'happy' },
  { name: 'Otter', src: otter, mood: 'idle' },
  { name: 'Mint Cube', src: mintCube, mood: 'idle' },
  { name: 'Lavender Antenna', src: lavenderAntenna, mood: 'question' },
  { name: 'Coral Cat', src: coralCat, mood: 'idle' },
  { name: 'Amber Industrial', src: amberIndustrial, mood: 'thinking' },
  { name: 'Koala', src: koala, mood: 'sleepy' },
  { name: 'Baby Dragon', src: babyDragon, mood: 'idle' },
  { name: 'Midnight Owl', src: midnightOwl, mood: 'question' },
  { name: 'Teal Astronaut', src: tealAstronaut, mood: 'idle' },
  { name: 'Axolotl', src: axolotl, mood: 'happy' },
  { name: 'Pocket Console', src: retroGameboy, mood: 'idle' },
  { name: 'Toucan', src: toucan, mood: 'question' },
  { name: 'Sea Turtle', src: seaTurtle, mood: 'idle' },
  { name: 'Alpaca', src: alpaca, mood: 'idle' },
  { name: 'Chameleon', src: chameleon, mood: 'thinking' },
  { name: 'Moss Bot', src: mossBot, mood: 'idle' },
  { name: 'Sakura Bot', src: sakuraBot, mood: 'idle' },
  { name: 'Fruit Bat', src: fruitBat, mood: 'sleepy' },
  { name: 'Cassette Bot', src: cassetteBot, mood: 'happy' },
];

/**
 * The bots perched on the hero window. `sink` is the empty space under the
 * drawing, as a share of the 256px frame, so each one touches the edge.
 */
export const PERCHED_BOTS: (Bot & { sink: number })[] = [
  { name: 'Arctic Fox', src: arcticFox, mood: 'idle', sink: 21 / 256 },
  { name: 'Red Panda', src: redPanda, mood: 'question', sink: 40 / 256 },
  { name: 'Otter', src: otter, mood: 'happy', sink: 33 / 256 },
  { name: 'Mint Cube', src: mintCube, mood: 'thinking', sink: 42 / 256 },
  { name: 'Capybara', src: capybara, mood: 'sleepy', sink: 21 / 256 },
];
