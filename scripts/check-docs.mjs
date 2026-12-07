import { readdir, readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { auditOptionalChange, directoryEntries, loadOptionalPlanning } from './experiments.mjs';
import { expectedCapabilities } from './required-capabilities.mjs';
import { CORE_CRATES } from './verify-core-dependency.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const errors = [];
const relative = (file) => path.relative(root, file).split(path.sep).join('/');
const fail = (message) => errors.push(message);
const read = (file) => readFile(path.join(root, file), 'utf8');
const exists = async (file) => {
  try { return await stat(file); }
  catch (error) {
    if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return null;
    throw error;
  }
};

async function walk(dir) {
  const result = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    // `.lake` holds Lake-fetched packages and `vendor` the pinned Rats source;
    // both are external, generated or git-ignored trees, not this repository's
    // documentation.
    if (['.git', 'node_modules', '.runtime', '.local', '.mneme-loop', 'target', '.direnv', 'coverage', 'result', '.lake', 'vendor'].includes(entry.name)
      || entry.name.startsWith('result-')) continue;
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      const nested = await walk(file);
      for (let index = 0; index < nested.length; index++) result.push(nested[index]);
    }
    else if (entry.isFile()) result.push(file);
  }
  return result;
}

// Markdown documents are parsed once, by a CommonMark 0.31 block and inline
// parser that follows the reference implementation (commonmark.js) and adds
// GFM tables, strikethrough and footnote definitions. The checker reads three
// things from a parsed document: the destinations of inline links, images and
// link reference definitions; the heading IDs GitHub assigns; and the source
// with code block lines blanked, for prose checks.

const fromHexCodes = (codes) => String.fromCodePoint(...codes.split('+').map((hex) => Number.parseInt(hex, 16)));

// The HTML5 named character references: the 2125 names in WHATWG's
// entities.json that end in `;`, which are the ones CommonMark recognizes.
// Each entry is `codes:names`, the hexadecimal code points (joined by `+`) of
// the text every listed name decodes to. Any other `&name;` is literal text.
const namedEntities = new Map();
for (const entry of [
  '9:Tab a:NewLine 21:excl 22:QUOT,quot 23:num 24:dollar 25:percnt 26:AMP,amp 27:apos 28:lpar 29:rpar 2a:ast,midast',
  '2b:plus 2c:comma 2e:period 2f:sol 3a:colon 3b:semi 3c:LT,lt 3c+20d2:nvlt 3d:equals 3d+20e5:bne 3e:GT,gt',
  '3e+20d2:nvgt 3f:quest 40:commat 5b:lbrack,lsqb 5c:bsol 5d:rbrack,rsqb 5e:Hat 5f:UnderBar,lowbar',
  '60:DiacriticalGrave,grave 66+6a:fjlig 7b:lbrace,lcub 7c:VerticalLine,verbar,vert 7d:rbrace,rcub',
  'a0:NonBreakingSpace,nbsp a1:iexcl a2:cent a3:pound a4:curren a5:yen a6:brvbar a7:sect a8:Dot,DoubleDot,die,uml',
  'a9:COPY,copy aa:ordf ab:laquo ac:not ad:shy ae:REG,circledR,reg af:macr,strns b0:deg b1:PlusMinus,plusmn,pm',
  'b2:sup2 b3:sup3 b4:DiacriticalAcute,acute b5:micro b6:para b7:CenterDot,centerdot,middot b8:Cedilla,cedil',
  'b9:sup1 ba:ordm bb:raquo bc:frac14 bd:frac12,half be:frac34 bf:iquest c0:Agrave c1:Aacute c2:Acirc c3:Atilde',
  'c4:Auml c5:Aring,angst c6:AElig c7:Ccedil c8:Egrave c9:Eacute ca:Ecirc cb:Euml cc:Igrave cd:Iacute ce:Icirc',
  'cf:Iuml d0:ETH d1:Ntilde d2:Ograve d3:Oacute d4:Ocirc d5:Otilde d6:Ouml d7:times d8:Oslash d9:Ugrave da:Uacute',
  'db:Ucirc dc:Uuml dd:Yacute de:THORN df:szlig e0:agrave e1:aacute e2:acirc e3:atilde e4:auml e5:aring e6:aelig',
  'e7:ccedil e8:egrave e9:eacute ea:ecirc eb:euml ec:igrave ed:iacute ee:icirc ef:iuml f0:eth f1:ntilde f2:ograve',
  'f3:oacute f4:ocirc f5:otilde f6:ouml f7:div,divide f8:oslash f9:ugrave fa:uacute fb:ucirc fc:uuml fd:yacute',
  'fe:thorn ff:yuml 100:Amacr 101:amacr 102:Abreve 103:abreve 104:Aogon 105:aogon 106:Cacute 107:cacute 108:Ccirc',
  '109:ccirc 10a:Cdot 10b:cdot 10c:Ccaron 10d:ccaron 10e:Dcaron 10f:dcaron 110:Dstrok 111:dstrok 112:Emacr',
  '113:emacr 116:Edot 117:edot 118:Eogon 119:eogon 11a:Ecaron 11b:ecaron 11c:Gcirc 11d:gcirc 11e:Gbreve 11f:gbreve',
  '120:Gdot 121:gdot 122:Gcedil 124:Hcirc 125:hcirc 126:Hstrok 127:hstrok 128:Itilde 129:itilde 12a:Imacr 12b:imacr',
  '12e:Iogon 12f:iogon 130:Idot 131:imath,inodot 132:IJlig 133:ijlig 134:Jcirc 135:jcirc 136:Kcedil 137:kcedil',
  '138:kgreen 139:Lacute 13a:lacute 13b:Lcedil 13c:lcedil 13d:Lcaron 13e:lcaron 13f:Lmidot 140:lmidot 141:Lstrok',
  '142:lstrok 143:Nacute 144:nacute 145:Ncedil 146:ncedil 147:Ncaron 148:ncaron 149:napos 14a:ENG 14b:eng 14c:Omacr',
  '14d:omacr 150:Odblac 151:odblac 152:OElig 153:oelig 154:Racute 155:racute 156:Rcedil 157:rcedil 158:Rcaron',
  '159:rcaron 15a:Sacute 15b:sacute 15c:Scirc 15d:scirc 15e:Scedil 15f:scedil 160:Scaron 161:scaron 162:Tcedil',
  '163:tcedil 164:Tcaron 165:tcaron 166:Tstrok 167:tstrok 168:Utilde 169:utilde 16a:Umacr 16b:umacr 16c:Ubreve',
  '16d:ubreve 16e:Uring 16f:uring 170:Udblac 171:udblac 172:Uogon 173:uogon 174:Wcirc 175:wcirc 176:Ycirc 177:ycirc',
  '178:Yuml 179:Zacute 17a:zacute 17b:Zdot 17c:zdot 17d:Zcaron 17e:zcaron 192:fnof 1b5:imped 1f5:gacute 237:jmath',
  '2c6:circ 2c7:Hacek,caron 2d8:Breve,breve 2d9:DiacriticalDot,dot 2da:ring 2db:ogon 2dc:DiacriticalTilde,tilde',
  '2dd:DiacriticalDoubleAcute,dblac 311:DownBreve 391:Alpha 392:Beta 393:Gamma 394:Delta 395:Epsilon 396:Zeta',
  '397:Eta 398:Theta 399:Iota 39a:Kappa 39b:Lambda 39c:Mu 39d:Nu 39e:Xi 39f:Omicron 3a0:Pi 3a1:Rho 3a3:Sigma',
  '3a4:Tau 3a5:Upsilon 3a6:Phi 3a7:Chi 3a8:Psi 3a9:Omega,ohm 3b1:alpha 3b2:beta 3b3:gamma 3b4:delta',
  '3b5:epsi,epsilon 3b6:zeta 3b7:eta 3b8:theta 3b9:iota 3ba:kappa 3bb:lambda 3bc:mu 3bd:nu 3be:xi 3bf:omicron',
  '3c0:pi 3c1:rho 3c2:sigmaf,sigmav,varsigma 3c3:sigma 3c4:tau 3c5:upsi,upsilon 3c6:phi 3c7:chi 3c8:psi 3c9:omega',
  '3d1:thetasym,thetav,vartheta 3d2:Upsi,upsih 3d5:phiv,straightphi,varphi 3d6:piv,varpi 3dc:Gammad',
  '3dd:digamma,gammad 3f0:kappav,varkappa 3f1:rhov,varrho 3f5:epsiv,straightepsilon,varepsilon',
  '3f6:backepsilon,bepsi 401:IOcy 402:DJcy 403:GJcy 404:Jukcy 405:DScy 406:Iukcy 407:YIcy 408:Jsercy 409:LJcy',
  '40a:NJcy 40b:TSHcy 40c:KJcy 40e:Ubrcy 40f:DZcy 410:Acy 411:Bcy 412:Vcy 413:Gcy 414:Dcy 415:IEcy 416:ZHcy 417:Zcy',
  '418:Icy 419:Jcy 41a:Kcy 41b:Lcy 41c:Mcy 41d:Ncy 41e:Ocy 41f:Pcy 420:Rcy 421:Scy 422:Tcy 423:Ucy 424:Fcy 425:KHcy',
  '426:TScy 427:CHcy 428:SHcy 429:SHCHcy 42a:HARDcy 42b:Ycy 42c:SOFTcy 42d:Ecy 42e:YUcy 42f:YAcy 430:acy 431:bcy',
  '432:vcy 433:gcy 434:dcy 435:iecy 436:zhcy 437:zcy 438:icy 439:jcy 43a:kcy 43b:lcy 43c:mcy 43d:ncy 43e:ocy',
  '43f:pcy 440:rcy 441:scy 442:tcy 443:ucy 444:fcy 445:khcy 446:tscy 447:chcy 448:shcy 449:shchcy 44a:hardcy',
  '44b:ycy 44c:softcy 44d:ecy 44e:yucy 44f:yacy 451:iocy 452:djcy 453:gjcy 454:jukcy 455:dscy 456:iukcy 457:yicy',
  '458:jsercy 459:ljcy 45a:njcy 45b:tshcy 45c:kjcy 45e:ubrcy 45f:dzcy 2002:ensp 2003:emsp 2004:emsp13 2005:emsp14',
  '2007:numsp 2008:puncsp 2009:ThinSpace,thinsp 200a:VeryThinSpace,hairsp',
  '200b:NegativeMediumSpace,NegativeThickSpace,NegativeThinSpace,NegativeVeryThinSpace,ZeroWidthSpace 200c:zwnj',
  '200d:zwj 200e:lrm 200f:rlm 2010:dash,hyphen 2013:ndash 2014:mdash 2015:horbar 2016:Verbar,Vert',
  '2018:OpenCurlyQuote,lsquo 2019:CloseCurlyQuote,rsquo,rsquor 201a:lsquor,sbquo 201c:OpenCurlyDoubleQuote,ldquo',
  '201d:CloseCurlyDoubleQuote,rdquo,rdquor 201e:bdquo,ldquor 2020:dagger 2021:Dagger,ddagger 2022:bull,bullet',
  '2025:nldr 2026:hellip,mldr 2030:permil 2031:pertenk 2032:prime 2033:Prime 2034:tprime 2035:backprime,bprime',
  '2039:lsaquo 203a:rsaquo 203e:OverBar,oline 2041:caret 2043:hybull 2044:frasl 204f:bsemi 2057:qprime',
  '205f:MediumSpace 205f+200a:ThickSpace 2060:NoBreak 2061:ApplyFunction,af 2062:InvisibleTimes,it',
  '2063:InvisibleComma,ic 20ac:euro 20db:TripleDot,tdot 20dc:DotDot 2102:Copf,complexes 2105:incare 210a:gscr',
  '210b:HilbertSpace,Hscr,hamilt 210c:Hfr,Poincareplane 210d:Hopf,quaternions 210e:planckh',
  '210f:hbar,hslash,planck,plankv 2110:Iscr,imagline 2111:Ifr,Im,image,imagpart 2112:Laplacetrf,Lscr,lagran',
  '2113:ell 2115:Nopf,naturals 2116:numero 2117:copysr 2118:weierp,wp 2119:Popf,primes 211a:Qopf,rationals',
  '211b:Rscr,realine 211c:Re,Rfr,real,realpart 211d:Ropf,reals 211e:rx 2122:TRADE,trade 2124:Zopf,integers 2127:mho',
  '2128:Zfr,zeetrf 2129:iiota 212c:Bernoullis,Bscr,bernou 212d:Cayleys,Cfr 212f:escr 2130:Escr,expectation',
  '2131:Fouriertrf,Fscr 2133:Mellintrf,Mscr,phmmat 2134:order,orderof,oscr 2135:alefsym,aleph 2136:beth 2137:gimel',
  '2138:daleth 2145:CapitalDifferentialD,DD 2146:DifferentialD,dd 2147:ExponentialE,ee,exponentiale',
  '2148:ImaginaryI,ii 2153:frac13 2154:frac23 2155:frac15 2156:frac25 2157:frac35 2158:frac45 2159:frac16',
  '215a:frac56 215b:frac18 215c:frac38 215d:frac58 215e:frac78 2190:LeftArrow,ShortLeftArrow,larr,leftarrow,slarr',
  '2191:ShortUpArrow,UpArrow,uarr,uparrow 2192:RightArrow,ShortRightArrow,rarr,rightarrow,srarr',
  '2193:DownArrow,ShortDownArrow,darr,downarrow 2194:LeftRightArrow,harr,leftrightarrow',
  '2195:UpDownArrow,updownarrow,varr 2196:UpperLeftArrow,nwarr,nwarrow 2197:UpperRightArrow,nearr,nearrow',
  '2198:LowerRightArrow,searr,searrow 2199:LowerLeftArrow,swarr,swarrow 219a:nlarr,nleftarrow',
  '219b:nrarr,nrightarrow 219d:rarrw,rightsquigarrow 219d+338:nrarrw 219e:Larr,twoheadleftarrow 219f:Uarr',
  '21a0:Rarr,twoheadrightarrow 21a1:Darr 21a2:larrtl,leftarrowtail 21a3:rarrtl,rightarrowtail',
  '21a4:LeftTeeArrow,mapstoleft 21a5:UpTeeArrow,mapstoup 21a6:RightTeeArrow,map,mapsto 21a7:DownTeeArrow,mapstodown',
  '21a9:hookleftarrow,larrhk 21aa:hookrightarrow,rarrhk 21ab:larrlp,looparrowleft 21ac:looparrowright,rarrlp',
  '21ad:harrw,leftrightsquigarrow 21ae:nharr,nleftrightarrow 21b0:Lsh,lsh 21b1:Rsh,rsh 21b2:ldsh 21b3:rdsh',
  '21b5:crarr 21b6:cularr,curvearrowleft 21b7:curarr,curvearrowright 21ba:circlearrowleft,olarr',
  '21bb:circlearrowright,orarr 21bc:LeftVector,leftharpoonup,lharu 21bd:DownLeftVector,leftharpoondown,lhard',
  '21be:RightUpVector,uharr,upharpoonright 21bf:LeftUpVector,uharl,upharpoonleft',
  '21c0:RightVector,rharu,rightharpoonup 21c1:DownRightVector,rhard,rightharpoondown',
  '21c2:RightDownVector,dharr,downharpoonright 21c3:LeftDownVector,dharl,downharpoonleft',
  '21c4:RightArrowLeftArrow,rightleftarrows,rlarr 21c5:UpArrowDownArrow,udarr',
  '21c6:LeftArrowRightArrow,leftrightarrows,lrarr 21c7:leftleftarrows,llarr 21c8:upuparrows,uuarr',
  '21c9:rightrightarrows,rrarr 21ca:ddarr,downdownarrows 21cb:ReverseEquilibrium,leftrightharpoons,lrhar',
  '21cc:Equilibrium,rightleftharpoons,rlhar 21cd:nLeftarrow,nlArr 21ce:nLeftrightarrow,nhArr 21cf:nRightarrow,nrArr',
  '21d0:DoubleLeftArrow,Leftarrow,lArr 21d1:DoubleUpArrow,Uparrow,uArr',
  '21d2:DoubleRightArrow,Implies,Rightarrow,rArr 21d3:DoubleDownArrow,Downarrow,dArr',
  '21d4:DoubleLeftRightArrow,Leftrightarrow,hArr,iff 21d5:DoubleUpDownArrow,Updownarrow,vArr 21d6:nwArr 21d7:neArr',
  '21d8:seArr 21d9:swArr 21da:Lleftarrow,lAarr 21db:Rrightarrow,rAarr 21dd:zigrarr 21e4:LeftArrowBar,larrb',
  '21e5:RightArrowBar,rarrb 21f5:DownArrowUpArrow,duarr 21fd:loarr 21fe:roarr 21ff:hoarr 2200:ForAll,forall',
  '2201:comp,complement 2202:PartialD,part 2202+338:npart 2203:Exists,exist 2204:NotExists,nexist,nexists',
  '2205:empty,emptyset,emptyv,varnothing 2207:Del,nabla 2208:Element,in,isin,isinv 2209:NotElement,notin,notinva',
  '220b:ReverseElement,SuchThat,ni,niv 220c:NotReverseElement,notni,notniva 220f:Product,prod 2210:Coproduct,coprod',
  '2211:Sum,sum 2212:minus 2213:MinusPlus,mnplus,mp 2214:dotplus,plusdo',
  '2216:Backslash,setminus,setmn,smallsetminus,ssetmn 2217:lowast 2218:SmallCircle,compfn 221a:Sqrt,radic',
  '221d:Proportional,prop,propto,varpropto,vprop 221e:infin 221f:angrt 2220:ang,angle 2220+20d2:nang',
  '2221:angmsd,measuredangle 2222:angsph 2223:VerticalBar,mid,shortmid,smid',
  '2224:NotVerticalBar,nmid,nshortmid,nsmid 2225:DoubleVerticalBar,par,parallel,shortparallel,spar',
  '2226:NotDoubleVerticalBar,npar,nparallel,nshortparallel,nspar 2227:and,wedge 2228:or,vee 2229:cap 2229+fe00:caps',
  '222a:cup 222a+fe00:cups 222b:Integral,int 222c:Int 222d:iiint,tint 222e:ContourIntegral,conint,oint',
  '222f:Conint,DoubleContourIntegral 2230:Cconint 2231:cwint 2232:ClockwiseContourIntegral,cwconint',
  '2233:CounterClockwiseContourIntegral,awconint 2234:Therefore,there4,therefore 2235:Because,becaus,because',
  '2236:ratio 2237:Colon,Proportion 2238:dotminus,minusd 223a:mDDot 223b:homtht 223c:Tilde,sim,thicksim,thksim',
  '223c+20d2:nvsim 223d:backsim,bsim 223d+331:race 223e:ac,mstpos 223e+333:acE 223f:acd',
  '2240:VerticalTilde,wr,wreath 2241:NotTilde,nsim 2242:EqualTilde,eqsim,esim 2242+338:NotEqualTilde,nesim',
  '2243:TildeEqual,sime,simeq 2244:NotTildeEqual,nsime,nsimeq 2245:TildeFullEqual,cong 2246:simne',
  '2247:NotTildeFullEqual,ncong 2248:TildeTilde,ap,approx,asymp,thickapprox,thkap 2249:NotTildeTilde,nap,napprox',
  '224a:ape,approxeq 224b:apid 224b+338:napid 224c:backcong,bcong 224d:CupCap,asympeq 224d+20d2:nvap',
  '224e:Bumpeq,HumpDownHump,bump 224e+338:NotHumpDownHump,nbump 224f:HumpEqual,bumpe,bumpeq',
  '224f+338:NotHumpEqual,nbumpe 2250:DotEqual,doteq,esdot 2250+338:nedot 2251:doteqdot,eDot',
  '2252:efDot,fallingdotseq 2253:erDot,risingdotseq 2254:Assign,colone,coloneq 2255:ecolon,eqcolon 2256:ecir,eqcirc',
  '2257:circeq,cire 2259:wedgeq 225a:veeeq 225c:triangleq,trie 225f:equest,questeq 2260:NotEqual,ne',
  '2261:Congruent,equiv 2261+20e5:bnequiv 2262:NotCongruent,nequiv 2264:le,leq 2264+20d2:nvle',
  '2265:GreaterEqual,ge,geq 2265+20d2:nvge 2266:LessFullEqual,lE,leqq 2266+338:nlE,nleqq',
  '2267:GreaterFullEqual,gE,geqq 2267+338:NotGreaterFullEqual,ngE,ngeqq 2268:lnE,lneqq 2268+fe00:lvertneqq,lvnE',
  '2269:gnE,gneqq 2269+fe00:gvertneqq,gvnE 226a:Lt,NestedLessLess,ll 226a+338:NotLessLess,nLtv 226a+20d2:nLt',
  '226b:Gt,NestedGreaterGreater,gg 226b+338:NotGreaterGreater,nGtv 226b+20d2:nGt 226c:between,twixt 226d:NotCupCap',
  '226e:NotLess,nless,nlt 226f:NotGreater,ngt,ngtr 2270:NotLessEqual,nle,nleq 2271:NotGreaterEqual,nge,ngeq',
  '2272:LessTilde,lesssim,lsim 2273:GreaterTilde,gsim,gtrsim 2274:NotLessTilde,nlsim 2275:NotGreaterTilde,ngsim',
  '2276:LessGreater,lessgtr,lg 2277:GreaterLess,gl,gtrless 2278:NotLessGreater,ntlg 2279:NotGreaterLess,ntgl',
  '227a:Precedes,pr,prec 227b:Succeeds,sc,succ 227c:PrecedesSlantEqual,prcue,preccurlyeq',
  '227d:SucceedsSlantEqual,sccue,succcurlyeq 227e:PrecedesTilde,precsim,prsim 227f:SucceedsTilde,scsim,succsim',
  '227f+338:NotSucceedsTilde 2280:NotPrecedes,npr,nprec 2281:NotSucceeds,nsc,nsucc 2282:sub,subset',
  '2282+20d2:NotSubset,nsubset,vnsub 2283:Superset,sup,supset 2283+20d2:NotSuperset,nsupset,vnsup 2284:nsub',
  '2285:nsup 2286:SubsetEqual,sube,subseteq 2287:SupersetEqual,supe,supseteq 2288:NotSubsetEqual,nsube,nsubseteq',
  '2289:NotSupersetEqual,nsupe,nsupseteq 228a:subne,subsetneq 228a+fe00:varsubsetneq,vsubne 228b:supne,supsetneq',
  '228b+fe00:varsupsetneq,vsupne 228d:cupdot 228e:UnionPlus,uplus 228f:SquareSubset,sqsub,sqsubset',
  '228f+338:NotSquareSubset 2290:SquareSuperset,sqsup,sqsupset 2290+338:NotSquareSuperset',
  '2291:SquareSubsetEqual,sqsube,sqsubseteq 2292:SquareSupersetEqual,sqsupe,sqsupseteq',
  '2293:SquareIntersection,sqcap 2293+fe00:sqcaps 2294:SquareUnion,sqcup 2294+fe00:sqcups 2295:CirclePlus,oplus',
  '2296:CircleMinus,ominus 2297:CircleTimes,otimes 2298:osol 2299:CircleDot,odot 229a:circledcirc,ocir',
  '229b:circledast,oast 229d:circleddash,odash 229e:boxplus,plusb 229f:boxminus,minusb 22a0:boxtimes,timesb',
  '22a1:dotsquare,sdotb 22a2:RightTee,vdash 22a3:LeftTee,dashv 22a4:DownTee,top 22a5:UpTee,bot,bottom,perp',
  '22a7:models 22a8:DoubleRightTee,vDash 22a9:Vdash 22aa:Vvdash 22ab:VDash 22ac:nvdash 22ad:nvDash 22ae:nVdash',
  '22af:nVDash 22b0:prurel 22b2:LeftTriangle,vartriangleleft,vltri 22b3:RightTriangle,vartriangleright,vrtri',
  '22b4:LeftTriangleEqual,ltrie,trianglelefteq 22b4+20d2:nvltrie 22b5:RightTriangleEqual,rtrie,trianglerighteq',
  '22b5+20d2:nvrtrie 22b6:origof 22b7:imof 22b8:multimap,mumap 22b9:hercon 22ba:intcal,intercal 22bb:veebar',
  '22bd:barvee 22be:angrtvb 22bf:lrtri 22c0:Wedge,bigwedge,xwedge 22c1:Vee,bigvee,xvee',
  '22c2:Intersection,bigcap,xcap 22c3:Union,bigcup,xcup 22c4:Diamond,diam,diamond 22c5:sdot 22c6:Star,sstarf',
  '22c7:divideontimes,divonx 22c8:bowtie 22c9:ltimes 22ca:rtimes 22cb:leftthreetimes,lthree',
  '22cc:rightthreetimes,rthree 22cd:backsimeq,bsime 22ce:curlyvee,cuvee 22cf:curlywedge,cuwed 22d0:Sub,Subset',
  '22d1:Sup,Supset 22d2:Cap 22d3:Cup 22d4:fork,pitchfork 22d5:epar 22d6:lessdot,ltdot 22d7:gtdot,gtrdot 22d8:Ll',
  '22d8+338:nLl 22d9:Gg,ggg 22d9+338:nGg 22da:LessEqualGreater,leg,lesseqgtr 22da+fe00:lesg',
  '22db:GreaterEqualLess,gel,gtreqless 22db+fe00:gesl 22de:cuepr,curlyeqprec 22df:cuesc,curlyeqsucc',
  '22e0:NotPrecedesSlantEqual,nprcue 22e1:NotSucceedsSlantEqual,nsccue 22e2:NotSquareSubsetEqual,nsqsube',
  '22e3:NotSquareSupersetEqual,nsqsupe 22e6:lnsim 22e7:gnsim 22e8:precnsim,prnsim 22e9:scnsim,succnsim',
  '22ea:NotLeftTriangle,nltri,ntriangleleft 22eb:NotRightTriangle,nrtri,ntriangleright',
  '22ec:NotLeftTriangleEqual,nltrie,ntrianglelefteq 22ed:NotRightTriangleEqual,nrtrie,ntrianglerighteq 22ee:vellip',
  '22ef:ctdot 22f0:utdot 22f1:dtdot 22f2:disin 22f3:isinsv 22f4:isins 22f5:isindot 22f5+338:notindot 22f6:notinvc',
  '22f7:notinvb 22f9:isinE 22f9+338:notinE 22fa:nisd 22fb:xnis 22fc:nis 22fd:notnivc 22fe:notnivb',
  '2305:barwed,barwedge 2306:Barwed,doublebarwedge 2308:LeftCeiling,lceil 2309:RightCeiling,rceil',
  '230a:LeftFloor,lfloor 230b:RightFloor,rfloor 230c:drcrop 230d:dlcrop 230e:urcrop 230f:ulcrop 2310:bnot',
  '2312:profline 2313:profsurf 2315:telrec 2316:target 231c:ulcorn,ulcorner 231d:urcorn,urcorner',
  '231e:dlcorn,llcorner 231f:drcorn,lrcorner 2322:frown,sfrown 2323:smile,ssmile 232d:cylcty 232e:profalar',
  '2336:topbot 233d:ovbar 233f:solbar 237c:angzarr 23b0:lmoust,lmoustache 23b1:rmoust,rmoustache',
  '23b4:OverBracket,tbrk 23b5:UnderBracket,bbrk 23b6:bbrktbrk 23dc:OverParenthesis 23dd:UnderParenthesis',
  '23de:OverBrace 23df:UnderBrace 23e2:trpezium 23e7:elinters 2423:blank 24c8:circledS,oS 2500:HorizontalLine,boxh',
  '2502:boxv 250c:boxdr 2510:boxdl 2514:boxur 2518:boxul 251c:boxvr 2524:boxvl 252c:boxhd 2534:boxhu 253c:boxvh',
  '2550:boxH 2551:boxV 2552:boxdR 2553:boxDr 2554:boxDR 2555:boxdL 2556:boxDl 2557:boxDL 2558:boxuR 2559:boxUr',
  '255a:boxUR 255b:boxuL 255c:boxUl 255d:boxUL 255e:boxvR 255f:boxVr 2560:boxVR 2561:boxvL 2562:boxVl 2563:boxVL',
  '2564:boxHd 2565:boxhD 2566:boxHD 2567:boxHu 2568:boxhU 2569:boxHU 256a:boxvH 256b:boxVh 256c:boxVH 2580:uhblk',
  '2584:lhblk 2588:block 2591:blk14 2592:blk12 2593:blk34 25a1:Square,squ,square',
  '25aa:FilledVerySmallSquare,blacksquare,squarf,squf 25ab:EmptyVerySmallSquare 25ad:rect 25ae:marker 25b1:fltns',
  '25b3:bigtriangleup,xutri 25b4:blacktriangle,utrif 25b5:triangle,utri 25b8:blacktriangleright,rtrif',
  '25b9:rtri,triangleright 25bd:bigtriangledown,xdtri 25be:blacktriangledown,dtrif 25bf:dtri,triangledown',
  '25c2:blacktriangleleft,ltrif 25c3:ltri,triangleleft 25ca:loz,lozenge 25cb:cir 25ec:tridot 25ef:bigcirc,xcirc',
  '25f8:ultri 25f9:urtri 25fa:lltri 25fb:EmptySmallSquare 25fc:FilledSmallSquare 2605:bigstar,starf 2606:star',
  '260e:phone 2640:female 2642:male 2660:spades,spadesuit 2663:clubs,clubsuit 2665:hearts,heartsuit',
  '2666:diamondsuit,diams 266a:sung 266d:flat 266e:natur,natural 266f:sharp 2713:check,checkmark 2717:cross',
  '2720:malt,maltese 2736:sext 2758:VerticalSeparator 2772:lbbrk 2773:rbbrk 27c8:bsolhsub 27c9:suphsol',
  '27e6:LeftDoubleBracket,lobrk 27e7:RightDoubleBracket,robrk 27e8:LeftAngleBracket,lang,langle',
  '27e9:RightAngleBracket,rang,rangle 27ea:Lang 27eb:Rang 27ec:loang 27ed:roang',
  '27f5:LongLeftArrow,longleftarrow,xlarr 27f6:LongRightArrow,longrightarrow,xrarr',
  '27f7:LongLeftRightArrow,longleftrightarrow,xharr 27f8:DoubleLongLeftArrow,Longleftarrow,xlArr',
  '27f9:DoubleLongRightArrow,Longrightarrow,xrArr 27fa:DoubleLongLeftRightArrow,Longleftrightarrow,xhArr',
  '27fc:longmapsto,xmap 27ff:dzigrarr 2902:nvlArr 2903:nvrArr 2904:nvHarr 2905:Map 290c:lbarr 290d:bkarow,rbarr',
  '290e:lBarr 290f:dbkarow,rBarr 2910:RBarr,drbkarow 2911:DDotrahd 2912:UpArrowBar 2913:DownArrowBar 2916:Rarrtl',
  '2919:latail 291a:ratail 291b:lAtail 291c:rAtail 291d:larrfs 291e:rarrfs 291f:larrbfs 2920:rarrbfs 2923:nwarhk',
  '2924:nearhk 2925:hksearow,searhk 2926:hkswarow,swarhk 2927:nwnear 2928:nesear,toea 2929:seswar,tosa 292a:swnwar',
  '2933:rarrc 2933+338:nrarrc 2935:cudarrr 2936:ldca 2937:rdca 2938:cudarrl 2939:larrpl 293c:curarrm 293d:cularrp',
  '2945:rarrpl 2948:harrcir 2949:Uarrocir 294a:lurdshar 294b:ldrushar 294e:LeftRightVector 294f:RightUpDownVector',
  '2950:DownLeftRightVector 2951:LeftUpDownVector 2952:LeftVectorBar 2953:RightVectorBar 2954:RightUpVectorBar',
  '2955:RightDownVectorBar 2956:DownLeftVectorBar 2957:DownRightVectorBar 2958:LeftUpVectorBar',
  '2959:LeftDownVectorBar 295a:LeftTeeVector 295b:RightTeeVector 295c:RightUpTeeVector 295d:RightDownTeeVector',
  '295e:DownLeftTeeVector 295f:DownRightTeeVector 2960:LeftUpTeeVector 2961:LeftDownTeeVector 2962:lHar 2963:uHar',
  '2964:rHar 2965:dHar 2966:luruhar 2967:ldrdhar 2968:ruluhar 2969:rdldhar 296a:lharul 296b:llhard 296c:rharul',
  '296d:lrhard 296e:UpEquilibrium,udhar 296f:ReverseUpEquilibrium,duhar 2970:RoundImplies 2971:erarr 2972:simrarr',
  '2973:larrsim 2974:rarrsim 2975:rarrap 2976:ltlarr 2978:gtrarr 2979:subrarr 297b:suplarr 297c:lfisht 297d:rfisht',
  '297e:ufisht 297f:dfisht 2985:lopar 2986:ropar 298b:lbrke 298c:rbrke 298d:lbrkslu 298e:rbrksld 298f:lbrksld',
  '2990:rbrkslu 2991:langd 2992:rangd 2993:lparlt 2994:rpargt 2995:gtlPar 2996:ltrPar 299a:vzigzag 299c:vangrt',
  '299d:angrtvbd 29a4:ange 29a5:range 29a6:dwangle 29a7:uwangle 29a8:angmsdaa 29a9:angmsdab 29aa:angmsdac',
  '29ab:angmsdad 29ac:angmsdae 29ad:angmsdaf 29ae:angmsdag 29af:angmsdah 29b0:bemptyv 29b1:demptyv 29b2:cemptyv',
  '29b3:raemptyv 29b4:laemptyv 29b5:ohbar 29b6:omid 29b7:opar 29b9:operp 29bb:olcross 29bc:odsold 29be:olcir',
  '29bf:ofcir 29c0:olt 29c1:ogt 29c2:cirscir 29c3:cirE 29c4:solb 29c5:bsolb 29c9:boxbox 29cd:trisb 29ce:rtriltri',
  '29cf:LeftTriangleBar 29cf+338:NotLeftTriangleBar 29d0:RightTriangleBar 29d0+338:NotRightTriangleBar 29dc:iinfin',
  '29dd:infintie 29de:nvinfin 29e3:eparsl 29e4:smeparsl 29e5:eqvparsl 29eb:blacklozenge,lozf 29f4:RuleDelayed',
  '29f6:dsol 2a00:bigodot,xodot 2a01:bigoplus,xoplus 2a02:bigotimes,xotime 2a04:biguplus,xuplus',
  '2a06:bigsqcup,xsqcup 2a0c:iiiint,qint 2a0d:fpartint 2a10:cirfnint 2a11:awint 2a12:rppolint 2a13:scpolint',
  '2a14:npolint 2a15:pointint 2a16:quatint 2a17:intlarhk 2a22:pluscir 2a23:plusacir 2a24:simplus 2a25:plusdu',
  '2a26:plussim 2a27:plustwo 2a29:mcomma 2a2a:minusdu 2a2d:loplus 2a2e:roplus 2a2f:Cross 2a30:timesd 2a31:timesbar',
  '2a33:smashp 2a34:lotimes 2a35:rotimes 2a36:otimesas 2a37:Otimes 2a38:odiv 2a39:triplus 2a3a:triminus',
  '2a3b:tritime 2a3c:intprod,iprod 2a3f:amalg 2a40:capdot 2a42:ncup 2a43:ncap 2a44:capand 2a45:cupor 2a46:cupcap',
  '2a47:capcup 2a48:cupbrcap 2a49:capbrcup 2a4a:cupcup 2a4b:capcap 2a4c:ccups 2a4d:ccaps 2a50:ccupssm 2a53:And',
  '2a54:Or 2a55:andand 2a56:oror 2a57:orslope 2a58:andslope 2a5a:andv 2a5b:orv 2a5c:andd 2a5d:ord 2a5f:wedbar',
  '2a66:sdote 2a6a:simdot 2a6d:congdot 2a6d+338:ncongdot 2a6e:easter 2a6f:apacir 2a70:apE 2a70+338:napE 2a71:eplus',
  '2a72:pluse 2a73:Esim 2a74:Colone 2a75:Equal 2a77:ddotseq,eDDot 2a78:equivDD 2a79:ltcir 2a7a:gtcir 2a7b:ltquest',
  '2a7c:gtquest 2a7d:LessSlantEqual,leqslant,les 2a7d+338:NotLessSlantEqual,nleqslant,nles',
  '2a7e:GreaterSlantEqual,geqslant,ges 2a7e+338:NotGreaterSlantEqual,ngeqslant,nges 2a7f:lesdot 2a80:gesdot',
  '2a81:lesdoto 2a82:gesdoto 2a83:lesdotor 2a84:gesdotol 2a85:lap,lessapprox 2a86:gap,gtrapprox 2a87:lne,lneq',
  '2a88:gne,gneq 2a89:lnap,lnapprox 2a8a:gnap,gnapprox 2a8b:lEg,lesseqqgtr 2a8c:gEl,gtreqqless 2a8d:lsime',
  '2a8e:gsime 2a8f:lsimg 2a90:gsiml 2a91:lgE 2a92:glE 2a93:lesges 2a94:gesles 2a95:els,eqslantless',
  '2a96:egs,eqslantgtr 2a97:elsdot 2a98:egsdot 2a99:el 2a9a:eg 2a9d:siml 2a9e:simg 2a9f:simlE 2aa0:simgE',
  '2aa1:LessLess 2aa1+338:NotNestedLessLess 2aa2:GreaterGreater 2aa2+338:NotNestedGreaterGreater 2aa4:glj 2aa5:gla',
  '2aa6:ltcc 2aa7:gtcc 2aa8:lescc 2aa9:gescc 2aaa:smt 2aab:lat 2aac:smte 2aac+fe00:smtes 2aad:late 2aad+fe00:lates',
  '2aae:bumpE 2aaf:PrecedesEqual,pre,preceq 2aaf+338:NotPrecedesEqual,npre,npreceq 2ab0:SucceedsEqual,sce,succeq',
  '2ab0+338:NotSucceedsEqual,nsce,nsucceq 2ab3:prE 2ab4:scE 2ab5:precneqq,prnE 2ab6:scnE,succneqq',
  '2ab7:prap,precapprox 2ab8:scap,succapprox 2ab9:precnapprox,prnap 2aba:scnap,succnapprox 2abb:Pr 2abc:Sc',
  '2abd:subdot 2abe:supdot 2abf:subplus 2ac0:supplus 2ac1:submult 2ac2:supmult 2ac3:subedot 2ac4:supedot',
  '2ac5:subE,subseteqq 2ac5+338:nsubE,nsubseteqq 2ac6:supE,supseteqq 2ac6+338:nsupE,nsupseteqq 2ac7:subsim',
  '2ac8:supsim 2acb:subnE,subsetneqq 2acb+fe00:varsubsetneqq,vsubnE 2acc:supnE,supsetneqq',
  '2acc+fe00:varsupsetneqq,vsupnE 2acf:csub 2ad0:csup 2ad1:csube 2ad2:csupe 2ad3:subsup 2ad4:supsub 2ad5:subsub',
  '2ad6:supsup 2ad7:suphsub 2ad8:supdsub 2ad9:forkv 2ada:topfork 2adb:mlcp 2ae4:Dashv,DoubleLeftTee 2ae6:Vdashl',
  '2ae7:Barv 2ae8:vBar 2ae9:vBarv 2aeb:Vbar 2aec:Not 2aed:bNot 2aee:rnmid 2aef:cirmid 2af0:midcir 2af1:topcir',
  '2af2:nhpar 2af3:parsim 2afd:parsl 2afd+20e5:nparsl fb00:fflig fb01:filig fb02:fllig fb03:ffilig fb04:ffllig',
  '1d49c:Ascr 1d49e:Cscr 1d49f:Dscr 1d4a2:Gscr 1d4a5:Jscr 1d4a6:Kscr 1d4a9:Nscr 1d4aa:Oscr 1d4ab:Pscr 1d4ac:Qscr',
  '1d4ae:Sscr 1d4af:Tscr 1d4b0:Uscr 1d4b1:Vscr 1d4b2:Wscr 1d4b3:Xscr 1d4b4:Yscr 1d4b5:Zscr 1d4b6:ascr 1d4b7:bscr',
  '1d4b8:cscr 1d4b9:dscr 1d4bb:fscr 1d4bd:hscr 1d4be:iscr 1d4bf:jscr 1d4c0:kscr 1d4c1:lscr 1d4c2:mscr 1d4c3:nscr',
  '1d4c5:pscr 1d4c6:qscr 1d4c7:rscr 1d4c8:sscr 1d4c9:tscr 1d4ca:uscr 1d4cb:vscr 1d4cc:wscr 1d4cd:xscr 1d4ce:yscr',
  '1d4cf:zscr 1d504:Afr 1d505:Bfr 1d507:Dfr 1d508:Efr 1d509:Ffr 1d50a:Gfr 1d50d:Jfr 1d50e:Kfr 1d50f:Lfr 1d510:Mfr',
  '1d511:Nfr 1d512:Ofr 1d513:Pfr 1d514:Qfr 1d516:Sfr 1d517:Tfr 1d518:Ufr 1d519:Vfr 1d51a:Wfr 1d51b:Xfr 1d51c:Yfr',
  '1d51e:afr 1d51f:bfr 1d520:cfr 1d521:dfr 1d522:efr 1d523:ffr 1d524:gfr 1d525:hfr 1d526:ifr 1d527:jfr 1d528:kfr',
  '1d529:lfr 1d52a:mfr 1d52b:nfr 1d52c:ofr 1d52d:pfr 1d52e:qfr 1d52f:rfr 1d530:sfr 1d531:tfr 1d532:ufr 1d533:vfr',
  '1d534:wfr 1d535:xfr 1d536:yfr 1d537:zfr 1d538:Aopf 1d539:Bopf 1d53b:Dopf 1d53c:Eopf 1d53d:Fopf 1d53e:Gopf',
  '1d540:Iopf 1d541:Jopf 1d542:Kopf 1d543:Lopf 1d544:Mopf 1d546:Oopf 1d54a:Sopf 1d54b:Topf 1d54c:Uopf 1d54d:Vopf',
  '1d54e:Wopf 1d54f:Xopf 1d550:Yopf 1d552:aopf 1d553:bopf 1d554:copf 1d555:dopf 1d556:eopf 1d557:fopf 1d558:gopf',
  '1d559:hopf 1d55a:iopf 1d55b:jopf 1d55c:kopf 1d55d:lopf 1d55e:mopf 1d55f:nopf 1d560:oopf 1d561:popf 1d562:qopf',
  '1d563:ropf 1d564:sopf 1d565:topf 1d566:uopf 1d567:vopf 1d568:wopf 1d569:xopf 1d56a:yopf 1d56b:zopf',
].join(' ').split(' ')) {
  const [codes, names] = entry.split(':');
  for (const name of names.split(',')) namedEntities.set(name, fromHexCodes(codes));
}
if (namedEntities.size !== 2125) throw new Error(`expected 2125 HTML5 named character references, found ${namedEntities.size}`);

// The decoded text of a character reference, or null for an unknown name.
function decodeEntity(entity) {
  if (entity[1] !== '#') return namedEntities.get(entity.slice(1, -1)) ?? null;
  const code = /^&#[xX]/.test(entity) ? Number.parseInt(entity.slice(3, -1), 16) : Number.parseInt(entity.slice(2, -1), 10);
  return code === 0 || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff) ? '\uFFFD' : String.fromCodePoint(code);
}
const reEscapable = /[!-/:-@[-`{-~]/;
const reEntityOrEscape = /\\[!-/:-@[-`{-~]|&(?:#[xX][0-9a-fA-F]{1,6}|#[0-9]{1,7}|[A-Za-z][A-Za-z0-9]{1,31});/g;
const unescapeString = (text) => text.replace(reEntityOrEscape, (match) => (match[0] === '\\' ? match[1] : decodeEntity(match) ?? match));

const TAGNAME = '[A-Za-z][A-Za-z0-9-]*';
const ATTRIBUTE = '(?:\\s+[a-zA-Z_:][a-zA-Z0-9:._-]*(?:\\s*=\\s*(?:[^"\'=<>`\\x00-\\x20]+|\'[^\']*\'|"[^"]*"))?)';
const OPENTAG = `<${TAGNAME}${ATTRIBUTE}*\\s*/?>`;
const CLOSETAG = `</${TAGNAME}\\s*[>]`;
const reHtmlTag = new RegExp(`(?:${OPENTAG}|${CLOSETAG}|<!-->|<!--->|<!--[\\s\\S]*?-->|[<][?][\\s\\S]*?[?][>]|<![A-Za-z]+[^>]*>|<!\\[CDATA\\[[\\s\\S]*?\\]\\]>)`, 'iy');
const reHtmlBlockOpen = [
  null,
  /^<(?:script|pre|textarea|style)(?:\s|>|$)/i,
  /^<!--/,
  /^<[?]/,
  /^<![A-Za-z]/,
  /^<!\[CDATA\[/,
  /^<[/]?(?:address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h[123456]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|nav|noframes|ol|optgroup|option|p|param|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul)(?:\s|[/]?[>]|$)/i,
  new RegExp(`^(?:${OPENTAG}|${CLOSETAG})\\s*$`, 'i'),
];
const reHtmlBlockClose = [null, /<\/(?:script|pre|textarea|style)>/i, /-->/, /\?>/, />/, /\]\]>/];

// Inline syntax read at a position (sticky regular expressions).
const reLinkLabel = /\[(?:[^\\[\]]|\\[\s\S]){0,1000}\]/y;
const reLinkTitle = /"(?:\\[\s\S]|[^\\"\x00])*"|'(?:\\[\s\S]|[^\\'\x00])*'|\((?:\\[\s\S]|[^\\()\x00])*\)/y;
const reLinkDestinationBraces = /<(?:[^<>\n\\\x00]|\\[\s\S])*>/y;
const reSpnl = /[ \t]*(?:\n[ \t]*)?/y;
const reLineEnd = /[ \t]*(?:\n|$)/y;
const reEntityHere = /&(?:#[xX][0-9a-fA-F]{1,6}|#[0-9]{1,7}|[A-Za-z][A-Za-z0-9]{1,31});/y;
const reAutolink = /<[A-Za-z][A-Za-z0-9.+-]{1,31}:[^<>\x00-\x20]*>/y;
const reEmailAutolink = /<[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*>/y;
// `:` and `w` may start a GFM extended autolink.
const reSpecialChar = /[\n\\`*_~[\]!<&:w]/g;

function matchAt(state, regex) {
  regex.lastIndex = state.pos;
  const match = regex.exec(state.subject);
  if (!match) return null;
  state.pos = regex.lastIndex;
  return match[0];
}

const linkLabelLength = (state) => {
  const label = matchAt(state, reLinkLabel);
  return label === null ? 0 : label.length;
};

// Link labels match under Unicode full case folding (CaseFolding.txt's C and F
// mappings, as cmark applies them). Per code point that is lowercasing except
// for these code points, generated from Python's `str.casefold` (Unicode
// 15.1): `code` folds to itself and `code:codes` to `codes`. Dotless `ı` folds
// to itself, so it never matches `i`; `ẞ` folds to `ss`.
const caseFoldExceptions = new Map();
for (const entry of [
  'b5:3bc df:73+73 149:2bc+6e 17f:73 1f0:6a+30c 345:3b9 390:3b9+308+301 3b0:3c5+308+301 3c2:3c3 3d0:3b2 3d1:3b8',
  '3d5:3c6 3d6:3c0 3f0:3ba 3f1:3c1 3f5:3b5 587:565+582 13a0 13a1 13a2 13a3 13a4 13a5 13a6 13a7 13a8 13a9 13aa 13ab',
  '13ac 13ad 13ae 13af 13b0 13b1 13b2 13b3 13b4 13b5 13b6 13b7 13b8 13b9 13ba 13bb 13bc 13bd 13be 13bf 13c0 13c1',
  '13c2 13c3 13c4 13c5 13c6 13c7 13c8 13c9 13ca 13cb 13cc 13cd 13ce 13cf 13d0 13d1 13d2 13d3 13d4 13d5 13d6 13d7',
  '13d8 13d9 13da 13db 13dc 13dd 13de 13df 13e0 13e1 13e2 13e3 13e4 13e5 13e6 13e7 13e8 13e9 13ea 13eb 13ec 13ed',
  '13ee 13ef 13f0 13f1 13f2 13f3 13f4 13f5 13f8:13f0 13f9:13f1 13fa:13f2 13fb:13f3 13fc:13f4 13fd:13f5 1c80:432',
  '1c81:434 1c82:43e 1c83:441 1c84:442 1c85:442 1c86:44a 1c87:463 1c88:a64b 1e96:68+331 1e97:74+308 1e98:77+30a',
  '1e99:79+30a 1e9a:61+2be 1e9b:1e61 1e9e:73+73 1f50:3c5+313 1f52:3c5+313+300 1f54:3c5+313+301 1f56:3c5+313+342',
  '1f80:1f00+3b9 1f81:1f01+3b9 1f82:1f02+3b9 1f83:1f03+3b9 1f84:1f04+3b9 1f85:1f05+3b9 1f86:1f06+3b9 1f87:1f07+3b9',
  '1f88:1f00+3b9 1f89:1f01+3b9 1f8a:1f02+3b9 1f8b:1f03+3b9 1f8c:1f04+3b9 1f8d:1f05+3b9 1f8e:1f06+3b9 1f8f:1f07+3b9',
  '1f90:1f20+3b9 1f91:1f21+3b9 1f92:1f22+3b9 1f93:1f23+3b9 1f94:1f24+3b9 1f95:1f25+3b9 1f96:1f26+3b9 1f97:1f27+3b9',
  '1f98:1f20+3b9 1f99:1f21+3b9 1f9a:1f22+3b9 1f9b:1f23+3b9 1f9c:1f24+3b9 1f9d:1f25+3b9 1f9e:1f26+3b9 1f9f:1f27+3b9',
  '1fa0:1f60+3b9 1fa1:1f61+3b9 1fa2:1f62+3b9 1fa3:1f63+3b9 1fa4:1f64+3b9 1fa5:1f65+3b9 1fa6:1f66+3b9 1fa7:1f67+3b9',
  '1fa8:1f60+3b9 1fa9:1f61+3b9 1faa:1f62+3b9 1fab:1f63+3b9 1fac:1f64+3b9 1fad:1f65+3b9 1fae:1f66+3b9 1faf:1f67+3b9',
  '1fb2:1f70+3b9 1fb3:3b1+3b9 1fb4:3ac+3b9 1fb6:3b1+342 1fb7:3b1+342+3b9 1fbc:3b1+3b9 1fbe:3b9 1fc2:1f74+3b9',
  '1fc3:3b7+3b9 1fc4:3ae+3b9 1fc6:3b7+342 1fc7:3b7+342+3b9 1fcc:3b7+3b9 1fd2:3b9+308+300 1fd3:3b9+308+301',
  '1fd6:3b9+342 1fd7:3b9+308+342 1fe2:3c5+308+300 1fe3:3c5+308+301 1fe4:3c1+313 1fe6:3c5+342 1fe7:3c5+308+342',
  '1ff2:1f7c+3b9 1ff3:3c9+3b9 1ff4:3ce+3b9 1ff6:3c9+342 1ff7:3c9+342+3b9 1ffc:3c9+3b9 ab70:13a0 ab71:13a1 ab72:13a2',
  'ab73:13a3 ab74:13a4 ab75:13a5 ab76:13a6 ab77:13a7 ab78:13a8 ab79:13a9 ab7a:13aa ab7b:13ab ab7c:13ac ab7d:13ad',
  'ab7e:13ae ab7f:13af ab80:13b0 ab81:13b1 ab82:13b2 ab83:13b3 ab84:13b4 ab85:13b5 ab86:13b6 ab87:13b7 ab88:13b8',
  'ab89:13b9 ab8a:13ba ab8b:13bb ab8c:13bc ab8d:13bd ab8e:13be ab8f:13bf ab90:13c0 ab91:13c1 ab92:13c2 ab93:13c3',
  'ab94:13c4 ab95:13c5 ab96:13c6 ab97:13c7 ab98:13c8 ab99:13c9 ab9a:13ca ab9b:13cb ab9c:13cc ab9d:13cd ab9e:13ce',
  'ab9f:13cf aba0:13d0 aba1:13d1 aba2:13d2 aba3:13d3 aba4:13d4 aba5:13d5 aba6:13d6 aba7:13d7 aba8:13d8 aba9:13d9',
  'abaa:13da abab:13db abac:13dc abad:13dd abae:13de abaf:13df abb0:13e0 abb1:13e1 abb2:13e2 abb3:13e3 abb4:13e4',
  'abb5:13e5 abb6:13e6 abb7:13e7 abb8:13e8 abb9:13e9 abba:13ea abbb:13eb abbc:13ec abbd:13ed abbe:13ee abbf:13ef',
  'fb00:66+66 fb01:66+69 fb02:66+6c fb03:66+66+69 fb04:66+66+6c fb05:73+74 fb06:73+74 fb13:574+576 fb14:574+565',
  'fb15:574+56b fb16:57e+576 fb17:574+56d',
].join(' ').split(' ')) {
  const [code, folded = code] = entry.split(':');
  caseFoldExceptions.set(fromHexCodes(code), fromHexCodes(folded));
}
const caseFold = (text) => Array.from(text, (char) => caseFoldExceptions.get(char) ?? char.toLowerCase()).join('');
const normalizeLabel = (label) => caseFold(label.slice(1, -1).replace(/^[ \t\r\n]+|[ \t\r\n]+$/g, '').replace(/[ \t\r\n]+/g, ' '));

function parseLinkDestination(state) {
  const braced = matchAt(state, reLinkDestinationBraces);
  if (braced !== null) return unescapeString(braced.slice(1, -1));
  const { subject } = state;
  if (subject[state.pos] === '<') return null;
  const start = state.pos;
  let depth = 0;
  while (state.pos < subject.length) {
    const char = subject[state.pos];
    if (char === '\\' && reEscapable.test(subject[state.pos + 1] ?? '')) state.pos += 2;
    else if (char === '(') { state.pos++; depth++; }
    else if (char === ')') {
      if (depth < 1) break;
      state.pos++;
      depth--;
    } else if (/[\x00-\x20\x7f]/.test(char)) break;
    else state.pos++;
  }
  if ((state.pos === start && subject[state.pos] !== ')') || depth !== 0) {
    state.pos = start;
    return null;
  }
  return unescapeString(subject.slice(start, state.pos));
}

// A link reference definition at the start of `subject`: records it and
// returns the characters it spans, or 0. A GFM footnote definition `[^x]:` is
// not a link reference definition, but a footnote label holds no whitespace,
// so `[^not a note]: url` is an ordinary one.
function parseReference(subject, references, definitions) {
  const state = { subject, pos: 0 };
  const labelLength = linkLabelLength(state);
  if (!labelLength || subject[state.pos] !== ':' || reFootnoteLabel.test(subject.slice(0, labelLength))) return 0;
  state.pos++;
  matchAt(state, reSpnl);
  const destination = parseLinkDestination(state);
  if (destination === null) return 0;
  const beforeTitle = state.pos;
  matchAt(state, reSpnl);
  const title = state.pos === beforeTitle ? null : matchAt(state, reLinkTitle);
  if (title === null || matchAt(state, reLineEnd) === null) {
    state.pos = beforeTitle;
    if (matchAt(state, reLineEnd) === null) return 0;
  }
  const label = normalizeLabel(subject.slice(0, labelLength));
  if (!label) return 0;
  if (!references.has(label)) references.set(label, destination);
  definitions.push(destination);
  return state.pos;
}

const isUnicodeWhitespace = (char) => /^[\t\n\f\r \p{Zs}]$/u.test(char);
const isPunctuation = (char) => /^[\p{P}\p{S}]$/u.test(char);
function charBefore(subject, index) {
  const low = subject.charCodeAt(index - 1);
  const high = subject.charCodeAt(index - 2);
  return low >= 0xdc00 && low <= 0xdfff && high >= 0xd800 && high <= 0xdbff ? subject.slice(index - 2, index) : subject[index - 1];
}

// Start positions of the maximal backtick runs of each length, scanned once
// so that finding the closer of every code span is linear overall.
function backtickRuns(subject) {
  const runs = new Map();
  for (const match of subject.matchAll(/`+/g)) {
    if (!runs.has(match[0].length)) runs.set(match[0].length, { starts: [], cursor: 0 });
    runs.get(match[0].length).starts.push(match.index);
  }
  return runs;
}
function closingRun(runs, length, from) {
  const entry = runs.get(length);
  if (!entry) return -1;
  while (entry.cursor < entry.starts.length && entry.starts[entry.cursor] < from) entry.cursor++;
  return entry.cursor < entry.starts.length ? entry.starts[entry.cursor] : -1;
}

function removeDelimiter(state, delimiter) {
  if (delimiter.prev) delimiter.prev.next = delimiter.next;
  if (delimiter.next) delimiter.next.prev = delimiter.prev;
  else state.delimiters = delimiter.prev;
}

// CommonMark's process-emphasis procedure; `~` runs follow cmark-gfm's
// strikethrough extension, which pairs only runs of equal length. A matched
// delimiter loses the characters it used; whatever remains renders as text.
function processEmphasis(state, stackBottom) {
  // Nothing above the bottom: return before walking down to it, so closing a
  // link that adds no delimiter costs O(1) however many are outstanding.
  if (state.delimiters === stackBottom) return;
  const openersBottom = new Map();
  let closer = state.delimiters;
  while (closer !== null && closer.prev !== stackBottom) closer = closer.prev;
  while (closer !== null) {
    if (!closer.canClose) {
      closer = closer.next;
      continue;
    }
    const key = `${closer.char}${closer.canOpen ? 3 : 0}${closer.origCount % 3}`;
    let opener = closer.prev;
    let found = false;
    while (opener !== null && opener !== stackBottom && opener !== openersBottom.get(key)) {
      const oddMatch = (closer.canOpen || opener.canClose) && closer.origCount % 3 !== 0
        && (opener.origCount + closer.origCount) % 3 === 0;
      if (opener.char === closer.char && opener.canOpen && !oddMatch) {
        found = true;
        break;
      }
      opener = opener.prev;
    }
    const oldCloser = closer;
    if (!found) {
      closer = closer.next;
      openersBottom.set(key, oldCloser.prev);
      if (!oldCloser.canOpen) removeDelimiter(state, oldCloser);
      continue;
    }
    if (closer.char === '~' && opener.count !== closer.count) {
      closer = closer.next;
      continue;
    }
    const used = closer.char === '~' ? closer.count : closer.count >= 2 && opener.count >= 2 ? 2 : 1;
    opener.count -= used;
    closer.count -= used;
    opener.next = closer;
    closer.prev = opener;
    if (opener.count === 0) removeDelimiter(state, opener);
    if (closer.count === 0) {
      closer = closer.next;
      removeDelimiter(state, oldCloser);
    }
  }
  while (state.delimiters !== null && state.delimiters !== stackBottom) removeDelimiter(state, state.delimiters);
}

function pushText(state, text, kind) {
  const node = { text, kind };
  state.nodes.push(node);
  return node;
}

// Text as cmark-gfm sees it: literal text, a backslash escape or an entity,
// decoded, even to whitespace such as `&NewLine;`. Code spans, autolinks, raw
// HTML, soft and hard line breaks, links, images and footnote references are
// other nodes.
const isTextNode = (node) => node !== undefined && (node.kind === undefined || node.kind === 'escaped');

// The label of the footnote reference an unmatched `[` at `nodeIndex` opens,
// or null, as cmark-gfm reads it: the node after the `[` must be text whose
// decoded first character is `^` (so `[&#94;x]` and `[\^x]` qualify) with
// something after that caret. The label is the decoded text after the `^` up
// to the first node that is not text. Unlike a definition's label, which
// stays raw source.
function footnoteReferenceLabel(nodes, nodeIndex) {
  const first = nodes[nodeIndex + 1];
  if (!isTextNode(first) || first.text[0] !== '^' || (first.text.length < 2 && nodes.length < nodeIndex + 3)) return null;
  let label = '';
  for (let index = nodeIndex + 1; isTextNode(nodes[index]); index++) label += nodes[index].text;
  return label.slice(1);
}

function addBracket(state, node, index, image) {
  const below = state.brackets;
  if (below) below.bracketAfter = true;
  // `linkBelow` is the nearest `[` (not `![`) opener under this one.
  const linkBelow = below && !below.image ? below : below?.linkBelow ?? null;
  state.brackets = {
    node, nodeIndex: state.nodes.length - 1, index, image, active: true, bracketAfter: false, prev: below, linkBelow,
    previousDelimiter: state.delimiters,
  };
}

// `]`: close the innermost bracket as an inline link, a full, collapsed or
// shortcut reference link, or else leave it as text. A link deactivates the
// `[` openers before it, so a link label never contains another link; an
// image label may.
function closeBracket(state, references) {
  const { subject } = state;
  const afterClose = ++state.pos;
  const opener = state.brackets;
  if (!opener || !opener.active) {
    if (opener) state.brackets = opener.prev;
    pushText(state, ']');
    return;
  }
  let destination = null;
  let matched = false;
  if (subject[state.pos] === '(') {
    state.pos++;
    matchAt(state, reSpnl);
    const target = parseLinkDestination(state);
    if (target !== null) {
      matchAt(state, reSpnl);
      if (/[ \t\n]/.test(subject[state.pos - 1])) matchAt(state, reLinkTitle);
      matchAt(state, reSpnl);
      if (subject[state.pos] === ')') {
        state.pos++;
        matched = true;
        destination = target;
      }
    }
    if (!matched) state.pos = afterClose;
  }
  if (!matched) {
    const beforeLabel = state.pos;
    const labelLength = linkLabelLength(state);
    let label = null;
    if (labelLength > 2) label = subject.slice(beforeLabel, beforeLabel + labelLength);
    else if (!opener.bracketAfter) label = subject.slice(opener.index, afterClose);
    if (labelLength === 0) state.pos = afterClose;
    matched = label !== null && references.has(normalizeLabel(label));
  }
  state.brackets = opener.prev;
  if (!matched) {
    state.pos = afterClose;
    // cmark-gfm: an unmatched `[^…]` with text after the caret is a footnote
    // reference, even after a `!` that opened no image (the `!` stays text).
    // It replaces everything from its `[`, nested links, images and footnote
    // references included, and resolves later, when every definition is
    // known: to its number, or else to `[^label]` text.
    const text = footnoteReferenceLabel(state.nodes, opener.nodeIndex);
    if (text !== null) {
      processEmphasis(state, opener.previousDelimiter);
      state.nodes.length = opener.nodeIndex;
      if (opener.image) pushText(state, '!');
      pushText(state, `[^${text}]`, 'footnote').label = normalizeLabel(`[${text}]`);
      return;
    }
    pushText(state, ']');
    return;
  }
  processEmphasis(state, opener.previousDelimiter);
  // The link or image replaces its `[` and holds the nodes after it. Each node
  // moves into a parent once, so nesting stays linear.
  const children = state.nodes.splice(opener.nodeIndex + 1);
  state.nodes.length = opener.nodeIndex;
  state.nodes.push({ kind: opener.image ? 'image' : 'link', text: '', children, destination });
  // A link deactivates every `[` opener below it. Openers are only pushed on
  // top, so every `[` under an inactive one is already inactive: the walk
  // follows `[` openers only and stops at the first inactive one, deactivating
  // each opener at most once over the whole parse.
  if (!opener.image) {
    const top = state.brackets;
    for (let bracket = top && !top.image ? top : top?.linkBelow; bracket?.active; bracket = bracket.linkBelow) bracket.active = false;
  }
}

function handleDelimiters(state, char) {
  const { subject } = state;
  const start = state.pos;
  let end = start;
  while (subject[end] === char) end++;
  const count = end - start;
  const before = start === 0 ? '\n' : charBefore(subject, start);
  const after = end >= subject.length ? '\n' : String.fromCodePoint(subject.codePointAt(end));
  const left = !isUnicodeWhitespace(after) && (!isPunctuation(after) || isUnicodeWhitespace(before) || isPunctuation(before));
  const right = !isUnicodeWhitespace(before) && (!isPunctuation(before) || isUnicodeWhitespace(after) || isPunctuation(after));
  const canOpen = char === '_' ? left && (!right || isPunctuation(before)) : left;
  const canClose = char === '_' ? right && (!left || isPunctuation(after)) : right;
  const node = pushText(state, char.repeat(count));
  state.pos = end;
  if (!(canOpen || canClose) || (char === '~' && count > 2)) return;
  node.delimiter = { char, count, origCount: count, canOpen, canClose, prev: state.delimiters, next: null };
  if (state.delimiters) state.delimiters.next = node.delimiter;
  state.delimiters = node.delimiter;
}

// GFM extended autolinks (spec §6.9) as cmark-gfm's autolink extension reads
// them at a `:` or `w` outside every bracket: the domain of a `www.` link, or
// the host after `http://`, `https://` or `ftp://`, then everything up to
// whitespace or `<`, less trailing punctuation, unbalanced `)` and a final
// entity-like `&name;`. The link is opaque, so `_` inside it is never
// emphasis.
const isAsciiAlpha = (char) => /^[A-Za-z]$/.test(char ?? '');
const isAsciiSpace = (char) => /^[ \t\n\v\f\r]$/.test(char ?? '');
// cmark-gfm's is_valid_hostchar for an ASCII character: neither whitespace
// nor punctuation.
const isHostChar = (char) => !/^[\t\n\f\r !-/:-@[-`{-~]$/.test(char);
// is_valid_hostchar for any character: cmark-gfm's Unicode whitespace and
// punctuation exclude symbols, so `€` is a host character and `«` is not.
const isHostCodePoint = (char) => (char < '\x80' ? isHostChar(char) : !/^[\p{Zs}\p{P}]$/u.test(char));

// cmark-gfm's check_domain over `subject` from `start`: the domain length, or
// 0 when it has `_` in one of its last two segments (unless it has more than
// ten) or, unless `allowShort`, no `.`. Like cmark-gfm, which reads bytes, it
// stops at the first non-ASCII character and never examines the first or the
// last one; a non-ASCII first character stops it at once, on its second byte.
function domainLength(subject, start, allowShort) {
  if (subject[start] > '\x7f') return allowShort ? 1 : 0;
  const size = subject.length - start;
  let dots = 0;
  let underscores = 0;
  let previousUnderscores = 0;
  let i = 1;
  for (; i < size - 1; i++) {
    if (subject[start + i] === '\\' && i < size - 2) i++;
    const char = subject[start + i];
    if (char === '_') underscores++;
    else if (char === '.') {
      previousUnderscores = underscores;
      underscores = 0;
      dots++;
    } else if (char > '\x7f' || (char !== '-' && !isHostChar(char))) break;
  }
  if ((previousUnderscores > 0 || underscores > 0) && dots <= 10) return 0;
  return allowShort || dots ? i : 0;
}

// cmark-gfm's autolink_delim: the end of the link that starts at `start`
// and runs `length` characters, after trimming its trailing delimiters.
function autolinkEnd(subject, start, length) {
  let end = length;
  let opening = 0;
  let closing = 0;
  for (let i = 0; i < end; i++) {
    if (subject[start + i] === '(') opening++;
    else if (subject[start + i] === ')') closing++;
  }
  while (end > 0) {
    const last = subject[start + end - 1];
    if (last === ')') {
      if (closing <= opening) return end;
      closing--;
      end--;
    } else if ('?!.,:*_~\'"'.includes(last)) end--;
    else if (last === ';') {
      let entityStart = end - 2;
      while (entityStart > 0 && isAsciiAlpha(subject[start + entityStart])) entityStart--;
      end = entityStart < end - 2 && subject[start + entityStart] === '&' ? entityStart : end - 1;
    } else return end;
  }
  return end;
}

// An extended autolink at `state.pos`, pushed as its address: for a `:`,
// the scheme letters already read as text are taken back into the link.
function extendedAutolink(state) {
  const { subject, pos } = state;
  if (state.brackets !== null) return false;
  let from = pos;
  let length;
  if (subject[pos] === ':') {
    if (subject.length - pos < 4 || subject[pos + 1] !== '/' || subject[pos + 2] !== '/') return false;
    while (from > 0 && isAsciiAlpha(subject[from - 1])) from--;
    const scheme = subject.slice(from, pos + 3).toLowerCase();
    const host = String.fromCodePoint(subject.codePointAt(pos + 3));
    if (!['http://', 'https://', 'ftp://'].includes(scheme) || !isHostCodePoint(host)) return false;
    const domain = domainLength(subject, pos + 3, true);
    if (domain === 0) return false;
    length = 3 + domain;
  } else {
    if (pos > 0 && !'*_~('.includes(subject[pos - 1]) && !isAsciiSpace(subject[pos - 1])) return false;
    if (!subject.startsWith('www.', pos)) return false;
    length = domainLength(subject, pos, false);
    if (length === 0) return false;
  }
  while (pos + length < subject.length && !isAsciiSpace(subject[pos + length]) && subject[pos + length] !== '<') length++;
  length = autolinkEnd(subject, pos, length);
  if (length === 0) return false;
  // Take the scheme back from the text nodes that hold it, as cmark-gfm's
  // cmark_node_unput does; letters are only ever plain text.
  for (let rewind = pos - from; rewind > 0;) {
    const last = state.nodes.at(-1);
    if (last === undefined || last.kind !== undefined || last.delimiter) break;
    const kept = Math.max(0, last.text.length - rewind);
    rewind -= last.text.length - kept;
    last.text = last.text.slice(0, kept);
    if (!last.text) state.nodes.pop();
  }
  pushText(state, subject.slice(from, pos + length), 'code');
  state.pos = pos + length;
  return true;
}

// A block's inline content as the nodes that survive parsing: text, code
// spans (and autolinks, extended ones included, as their address), raw HTML,
// line breaks, links and images `{ children, destination }` (the destination
// null for a reference link, whose definition is checked instead), and
// footnote references `{ text, label }`. Nothing is recorded while brackets
// are still open, since an enclosing footnote reference may yet discard what
// they hold; `inlineReferences` and `renderInline` read the final nodes.
function parseInline(subject, references) {
  const state = { subject, pos: 0, nodes: [], delimiters: null, brackets: null };
  const ticks = backtickRuns(subject);
  while (state.pos < subject.length) {
    const char = subject[state.pos];
    if (char === '\n') {
      const last = state.nodes.at(-1);
      if (last && last.kind === undefined && !last.delimiter) last.text = last.text.replace(/ +$/, '');
      pushText(state, '\n', 'softbreak');
      state.pos++;
      while (subject[state.pos] === ' ') state.pos++;
    } else if (char === '\\') {
      const next = subject[state.pos + 1];
      if (next === '\n') pushText(state, '\n', 'break');
      else if (next !== undefined && reEscapable.test(next)) pushText(state, next, 'escaped');
      else pushText(state, '\\');
      state.pos += next === '\n' || (next !== undefined && reEscapable.test(next)) ? 2 : 1;
    } else if (char === '`') {
      let end = state.pos;
      while (subject[end] === '`') end++;
      const close = closingRun(ticks, end - state.pos, end);
      if (close < 0) {
        pushText(state, subject.slice(state.pos, end), 'escaped');
        state.pos = end;
        continue;
      }
      let code = subject.slice(end, close).replace(/\n/g, ' ');
      if (code.length >= 2 && code[0] === ' ' && code.at(-1) === ' ' && /[^ ]/.test(code)) code = code.slice(1, -1);
      pushText(state, code, 'code');
      state.pos = close + (end - state.pos);
    } else if (char === '*' || char === '_' || char === '~') {
      handleDelimiters(state, char);
    } else if (char === '[') {
      addBracket(state, pushText(state, '['), state.pos, false);
      state.pos++;
    } else if (char === '!' && subject[state.pos + 1] === '[') {
      addBracket(state, pushText(state, '!['), state.pos + 1, true);
      state.pos += 2;
    } else if (char === ']') {
      closeBracket(state, references);
    } else if ((char === ':' || char === 'w') && extendedAutolink(state)) {
      continue;
    } else if (char === '<') {
      const autolink = matchAt(state, reAutolink) ?? matchAt(state, reEmailAutolink);
      if (autolink !== null) pushText(state, autolink.slice(1, -1), 'code');
      else if (matchAt(state, reHtmlTag) !== null) pushText(state, '', 'html');
      else {
        pushText(state, '<');
        state.pos++;
      }
    } else if (char === '&') {
      const entity = matchAt(state, reEntityHere);
      if (entity === null) {
        pushText(state, '&');
        state.pos++;
      } else {
        pushText(state, decodeEntity(entity) ?? entity, 'escaped');
      }
    } else {
      reSpecialChar.lastIndex = state.pos + 1;
      const next = reSpecialChar.exec(subject);
      const end = next ? next.index : subject.length;
      pushText(state, subject.slice(state.pos, end));
      state.pos = end;
    }
  }
  processEmphasis(state, null);
  return state.nodes;
}

// Appends, in document order, the inline link and image destinations of
// `nodes` to `destinations` and their footnote reference labels to
// `footnotes`. An image's alt text renders as plain text, so links and images
// inside it have no destination GitHub renders; its footnote references
// still take numbers. The walk keeps its own stack, so nesting depth is
// unbounded.
function inlineReferences(nodes, destinations, footnotes) {
  const pending = [[nodes, 0, false]];
  while (pending.length) {
    const frame = pending.at(-1);
    const node = frame[0][frame[1]++];
    if (node === undefined) pending.pop();
    else if (node.kind === 'footnote') footnotes.push(node.label);
    else if (node.kind === 'link' || node.kind === 'image') {
      if (node.destination !== null && !frame[2]) destinations.push(node.destination);
      pending.push([node.children, 0, frame[2] || node.kind === 'image']);
    }
  }
}

// The plain text GitHub renders for inline nodes: code spans keep their
// contents, links and images their label, autolinks their address; raw HTML
// and the delimiters of emphasis, strong emphasis and strikethrough render
// nothing. A defined footnote reference renders as its number (or nothing in
// an image's alt text, though it keeps that number) and an undefined one as
// `[^label]` text.
function renderInline(nodes, numbers) {
  let text = '';
  const pending = [[nodes, 0, false]];
  while (pending.length) {
    const frame = pending.at(-1);
    const node = frame[0][frame[1]++];
    if (node === undefined) pending.pop();
    else if (node.kind === 'link' || node.kind === 'image') pending.push([node.children, 0, frame[2] || node.kind === 'image']);
    else if (node.kind === 'footnote') {
      if (!numbers.has(node.label)) text += node.text;
      else if (!frame[2]) text += numbers.get(node.label);
    } else text += node.delimiter ? node.delimiter.char.repeat(node.delimiter.count) : node.text;
  }
  return text;
}

const CODE_INDENT = 4;
const isSpaceOrTab = (char) => char === ' ' || char === '\t';
const reMaybeSpecial = /[#`~*+_=<>0-9|:[-]/;
const reNonSpace = /[^ \t\f\v\r\n]/;
const reATXHeadingMarker = /^#{1,6}(?:[ \t]+|$)/;
const reCodeFence = /^`{3,}(?!.*`)|^~{3,}/;
// CommonMark §4.5: a closing fence is a run of the opening character at least
// as long as the opening run, followed only by spaces and tabs.
const reClosingCodeFence = /^(?:`{3,}|~{3,})(?=[ \t]*$)/;
const reSetextHeadingLine = /^(?:=+|-+)[ \t]*$/;
const reThematicBreak = /^(?:\*[ \t]*){3,}$|^(?:_[ \t]*){3,}$|^(?:-[ \t]*){3,}$/;
const reBulletListMarker = /^[*+-]/;
const reOrderedListMarker = /^(\d{1,9})([.)])/;
const canContain = (parent, child) => (parent === 'list' ? child === 'item'
  : (parent === 'document' || parent === 'blockquote' || parent === 'item' || parent === 'footnote') && child !== 'item');
const acceptsLines = (type) => type === 'paragraph' || type === 'code' || type === 'html';
const listsMatch = (list, item) => list.listType === item.listType && list.delimiter === item.delimiter
  && list.bulletChar === item.bulletChar;
// GitHub skips leading YAML front matter: a first line `---` through the next
// `---` or `...` line. It renders as a metadata table, never as Markdown.
const reFrontMatterOpen = /^---[ \t]*$/;
const reFrontMatterClose = /^(?:---|\.\.\.)[ \t]*$/;
// A GFM footnote definition opener, as cmark-gfm's scan_footnote_definition:
// the label holds no whitespace.
const reFootnoteDefinition = /^\[\^([^\] \t\r\n\0]+)\]:[ \t]*/;
const reFootnoteLabel = /^\[\^[^\] \t\r\n\0]+\]$/;
// A GFM table delimiter row: cells of `-` with optional `:` at either end.
const reTableDelimiterRow = /^\|?[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;

// The cells of a GFM table row. Only an unescaped `|` separates cells, even
// inside a code span, and `\|` in a cell is a literal `|`.
function tableCells(row) {
  let cells = row.trim();
  if (cells.startsWith('|')) cells = cells.slice(1);
  if (/(?<!\\)\|$/.test(cells)) cells = cells.slice(0, -1);
  return cells.split(/(?<!\\)\|/).map((cell) => cell.trim().replace(/\\\|/g, '|'));
}

// Block starts in CommonMark's precedence order. Each returns 0 when the line
// does not start that block, 1 for a container and 2 for a leaf.
const blockStarts = [
  (p) => {
    if (p.indented || p.line[p.nextNonspace] !== '>') return 0;
    p.advanceNextNonspace();
    p.advanceOffset(1, false);
    if (isSpaceOrTab(p.line[p.offset])) p.advanceOffset(1, true);
    p.closeUnmatchedBlocks();
    p.addChild('blockquote');
    return 1;
  },
  (p) => {
    const match = !p.indented && p.line.slice(p.nextNonspace).match(reATXHeadingMarker);
    if (!match) return 0;
    p.advanceNextNonspace();
    p.advanceOffset(match[0].length, false);
    p.closeUnmatchedBlocks();
    p.addChild('heading').content = p.line.slice(p.offset).replace(/^[ \t]*#+[ \t]*$/, '').replace(/[ \t]+#+[ \t]*$/, '');
    p.advanceOffset(p.line.length - p.offset, false);
    return 2;
  },
  (p) => {
    const match = !p.indented && p.line.slice(p.nextNonspace).match(reCodeFence);
    if (!match) return 0;
    p.closeUnmatchedBlocks();
    Object.assign(p.addChild('code'), { fenced: true, fenceChar: match[0][0], fenceLength: match[0].length, fenceOffset: p.indent });
    p.advanceNextNonspace();
    p.advanceOffset(match[0].length, false);
    return 2;
  },
  (p, container) => {
    if (p.indented || p.line[p.nextNonspace] !== '<') return 0;
    const rest = p.line.slice(p.nextNonspace);
    const lazy = !p.allClosed && !p.blank && p.tip.type === 'paragraph';
    for (let type = 1; type <= 7; type++) {
      if (reHtmlBlockOpen[type].test(rest) && (type < 7 || (container.type !== 'paragraph' && !lazy))) {
        p.closeUnmatchedBlocks();
        p.addChild('html').htmlType = type;
        return 2;
      }
    }
    return 0;
  },
  (p, container) => {
    const match = !p.indented && container.type === 'paragraph' && p.line.slice(p.nextNonspace).match(reSetextHeadingLine);
    if (!match) return 0;
    p.closeUnmatchedBlocks();
    container.content = p.stripDefinitions(container.content);
    if (!container.content) return 0;
    const heading = { type: 'heading', parent: container.parent, children: [], open: true, content: container.content };
    const siblings = container.parent.children;
    siblings[siblings.indexOf(container)] = heading;
    p.tip = heading;
    p.advanceOffset(p.line.length - p.offset, false);
    return 2;
  },
  (p) => {
    if (p.indented || !reThematicBreak.test(p.line.slice(p.nextNonspace))) return 0;
    p.closeUnmatchedBlocks();
    p.addChild('thematic');
    p.advanceOffset(p.line.length - p.offset, false);
    return 2;
  },
  // A GFM footnote definition is a container, like a block quote: its lines
  // after the first continue it when indented four columns, so a later
  // paragraph indented four spaces is footnote text, not indented code.
  (p) => {
    const match = !p.indented && p.line.slice(p.nextNonspace).match(reFootnoteDefinition);
    if (!match) return 0;
    p.advanceNextNonspace();
    p.advanceOffset(match[0].length, false);
    p.closeUnmatchedBlocks();
    p.addChild('footnote').label = normalizeLabel(`[${match[1]}]`);
    return 1;
  },
  (p, container) => {
    if (p.indented && container.type !== 'list') return 0;
    const data = p.parseListMarker(container);
    if (!data) return 0;
    p.closeUnmatchedBlocks();
    if (p.tip.type !== 'list' || !listsMatch(p.tip, data)) Object.assign(p.addChild('list'), data);
    Object.assign(p.addChild('item'), data);
    return 1;
  },
  (p) => {
    if (!p.indented || p.tip.type === 'paragraph' || p.blank) return 0;
    p.advanceOffset(CODE_INDENT, true);
    p.closeUnmatchedBlocks();
    p.addChild('code');
    return 2;
  },
  // A GFM table: a delimiter row after a paragraph whose last line, the
  // header row, has as many cells. Earlier lines stay a paragraph.
  (p, container) => {
    const delimiterRow = p.line.slice(p.nextNonspace);
    if (p.indented || container.type !== 'paragraph' || !reTableDelimiterRow.test(delimiterRow)) return 0;
    container.content = p.stripDefinitions(container.content);
    const rows = container.content.split('\n');
    rows.pop();
    const header = rows.pop();
    const columns = tableCells(delimiterRow).length;
    if (header === undefined || tableCells(header).length !== columns) return 0;
    p.closeUnmatchedBlocks();
    if (rows.length) {
      container.content = `${rows.join('\n')}\n`;
      p.finalize(container);
    } else {
      container.parent.children.pop();
      p.tip = container.parent;
    }
    Object.assign(p.addChild('table'), { content: `${header}\n`, columns });
    p.advanceOffset(p.line.length - p.offset, false);
    return 2;
  },
];

// The CommonMark block structure of a document (commonmark.js's algorithm):
// container blocks, paragraphs, headings and GFM table rows with their raw
// inline content, link reference definitions, and which source lines belong to
// code blocks.
class BlockParser {
  document = { type: 'document', parent: null, children: [], open: true };
  tip = this.document;
  oldtip = this.document;
  references = new Map();
  definitions = [];
  codeLines = new Set();
  lineNumber = -1;

  parse(text) {
    // A leading byte-order mark is not content.
    const lines = text.replace(/^\uFEFF/, '').split(/\r\n|\n|\r/);
    if (lines.at(-1) === '') lines.pop();
    const frontMatterEnd = reFrontMatterOpen.test(lines[0] ?? '')
      ? lines.findIndex((line, index) => index > 0 && reFrontMatterClose.test(line)) : -1;
    for (const [index, line] of lines.entries()) this.incorporateLine(index <= frontMatterEnd ? '' : line);
    while (this.tip) this.finalize(this.tip);
    return this;
  }

  incorporateLine(line) {
    this.line = line.replace(/\0/g, '\uFFFD');
    this.lineNumber++;
    this.offset = 0;
    this.column = 0;
    this.blank = false;
    this.partiallyConsumedTab = false;
    this.oldtip = this.tip;
    let container = this.document;
    for (let child = container.children.at(-1); child?.open; child = container.children.at(-1)) {
      container = child;
      this.findNextNonspace();
      const result = this.continueBlock(container);
      if (result === 2) return;
      if (result === 1) {
        container = container.parent;
        break;
      }
    }
    this.allClosed = container === this.oldtip;
    this.lastMatchedContainer = container;
    let matchedLeaf = container.type !== 'paragraph' && acceptsLines(container.type);
    while (!matchedLeaf) {
      this.findNextNonspace();
      if (!this.indented && !reMaybeSpecial.test(this.line[this.nextNonspace] ?? '')) {
        this.advanceNextNonspace();
        break;
      }
      let result = 0;
      for (const start of blockStarts) if ((result = start(this, container))) break;
      if (!result) {
        this.advanceNextNonspace();
        break;
      }
      container = this.tip;
      matchedLeaf = result === 2;
    }
    if (!this.allClosed && !this.blank && this.tip.type === 'paragraph') {
      this.addLine();
      return;
    }
    this.closeUnmatchedBlocks();
    if (acceptsLines(container.type)) {
      this.addLine();
      if (container.type === 'code') this.codeLines.add(this.lineNumber);
      if (container.type === 'html' && container.htmlType <= 5
        && reHtmlBlockClose[container.htmlType].test(this.line.slice(this.offset))) this.finalize(container);
    } else if (container.type === 'table') {
      // A table row; the delimiter row that opened the table was consumed.
      if (this.offset < this.line.length) this.addLine();
    } else if (this.offset < this.line.length && !this.blank) {
      this.addChild('paragraph');
      this.advanceNextNonspace();
      this.addLine();
    }
  }

  // 0: the line continues `container`; 1: it does not; 2: it closed a fence.
  continueBlock(container) {
    const { line } = this;
    switch (container.type) {
      case 'blockquote':
        if (this.indented || line[this.nextNonspace] !== '>') return 1;
        this.advanceNextNonspace();
        this.advanceOffset(1, false);
        if (isSpaceOrTab(line[this.offset])) this.advanceOffset(1, true);
        return 0;
      case 'item':
        if (this.blank) {
          if (!container.children.length) return 1;
          this.advanceNextNonspace();
        } else if (this.indent >= container.markerOffset + container.padding) {
          this.advanceOffset(container.markerOffset + container.padding, true);
        } else {
          return 1;
        }
        return 0;
      case 'heading':
      case 'thematic':
        return 1;
      case 'footnote':
        if (this.indent >= CODE_INDENT) this.advanceOffset(CODE_INDENT, true);
        else if (this.blank) this.advanceNextNonspace();
        else return 1;
        return 0;
      case 'code':
        if (container.fenced) {
          const match = this.indent <= 3 && line[this.nextNonspace] === container.fenceChar
            && line.slice(this.nextNonspace).match(reClosingCodeFence);
          if (match && match[0].length >= container.fenceLength) {
            this.codeLines.add(this.lineNumber);
            this.finalize(container);
            return 2;
          }
          for (let skip = container.fenceOffset; skip > 0 && isSpaceOrTab(line[this.offset]); skip--) this.advanceOffset(1, true);
          return 0;
        }
        if (this.indent >= CODE_INDENT) this.advanceOffset(CODE_INDENT, true);
        else if (this.blank) this.advanceNextNonspace();
        else return 1;
        return 0;
      case 'html':
        return this.blank && (container.htmlType === 6 || container.htmlType === 7) ? 1 : 0;
      case 'paragraph':
      case 'table':
        return this.blank ? 1 : 0;
      default:
        return 0;
    }
  }

  findNextNonspace() {
    let index = this.offset;
    let column = this.column;
    for (; index < this.line.length; index++) {
      if (this.line[index] === ' ') column++;
      else if (this.line[index] === '\t') column += 4 - (column % 4);
      else break;
    }
    this.blank = index >= this.line.length;
    this.nextNonspace = index;
    this.nextNonspaceColumn = column;
    this.indent = column - this.column;
    this.indented = this.indent >= CODE_INDENT;
  }

  advanceNextNonspace() {
    this.offset = this.nextNonspace;
    this.column = this.nextNonspaceColumn;
    this.partiallyConsumedTab = false;
  }

  // Advance `count` characters, or `count` columns when a tab may be only
  // partly consumed.
  advanceOffset(count, columns) {
    while (count > 0 && this.offset < this.line.length) {
      if (this.line[this.offset] === '\t') {
        const toTab = 4 - (this.column % 4);
        if (columns) {
          this.partiallyConsumedTab = toTab > count;
          const advance = Math.min(toTab, count);
          this.column += advance;
          if (!this.partiallyConsumedTab) this.offset++;
          count -= advance;
        } else {
          this.partiallyConsumedTab = false;
          this.column += toTab;
          this.offset++;
          count--;
        }
      } else {
        this.partiallyConsumedTab = false;
        this.offset++;
        this.column++;
        count--;
      }
    }
  }

  parseListMarker(container) {
    if (this.indent >= 4) return null;
    const rest = this.line.slice(this.nextNonspace);
    const data = { markerOffset: this.indent };
    let match = rest.match(reBulletListMarker);
    if (match) Object.assign(data, { listType: 'bullet', bulletChar: match[0] });
    else if ((match = rest.match(reOrderedListMarker)) && (container.type !== 'paragraph' || Number(match[1]) === 1)) {
      Object.assign(data, { listType: 'ordered', delimiter: match[2] });
    } else return null;
    const next = this.line[this.nextNonspace + match[0].length];
    if (next !== undefined && !isSpaceOrTab(next)) return null;
    // An item interrupting a paragraph cannot start blank.
    if (container.type === 'paragraph' && !reNonSpace.test(this.line.slice(this.nextNonspace + match[0].length))) return null;
    this.advanceNextNonspace();
    this.advanceOffset(match[0].length, true);
    const spacesStartColumn = this.column;
    const spacesStartOffset = this.offset;
    do this.advanceOffset(1, true);
    while (this.column - spacesStartColumn < 5 && isSpaceOrTab(this.line[this.offset]));
    const blankItem = this.offset >= this.line.length;
    const spacesAfterMarker = this.column - spacesStartColumn;
    if (spacesAfterMarker >= 5 || spacesAfterMarker < 1 || blankItem) {
      data.padding = match[0].length + 1;
      this.column = spacesStartColumn;
      this.offset = spacesStartOffset;
      this.partiallyConsumedTab = false;
      if (isSpaceOrTab(this.line[this.offset])) this.advanceOffset(1, true);
    } else {
      data.padding = match[0].length + spacesAfterMarker;
    }
    return data;
  }

  addLine() {
    if (this.partiallyConsumedTab) {
      this.offset++;
      this.tip.content += ' '.repeat(4 - (this.column % 4));
    }
    this.tip.content += `${this.line.slice(this.offset)}\n`;
  }

  addChild(type) {
    while (!canContain(this.tip.type, type)) this.finalize(this.tip);
    const node = { type, parent: this.tip, children: [], open: true, content: '' };
    this.tip.children.push(node);
    this.tip = node;
    return node;
  }

  closeUnmatchedBlocks() {
    if (this.allClosed) return;
    while (this.oldtip !== this.lastMatchedContainer) {
      const parent = this.oldtip.parent;
      this.finalize(this.oldtip);
      this.oldtip = parent;
    }
    this.allClosed = true;
  }

  finalize(block) {
    block.open = false;
    if (block.type === 'paragraph') block.content = this.stripDefinitions(block.content);
    this.tip = block.parent;
  }

  // Link reference definitions open a paragraph; they apply document-wide.
  stripDefinitions(content) {
    let consumed;
    while (content[0] === '[' && (consumed = parseReference(content, this.references, this.definitions))) {
      content = content.slice(consumed);
    }
    return content;
  }
}

// github-slugger@2.0.0: lowercase, delete every character its regex.js
// matches, then turn each space into `-`. The pattern below is the regex.js
// source of the npm tarball with integrity
// sha512-IaOQ9puYtjrkq7Y0Ygl9KDZnrf/aiUJYUpVf89y8kyaxbRG7Y1SrX/jaumrv81vc61+kiMempujsM3Yw7w5qcw==,
// with its one backtick written `\x60`. It was generated from Unicode 13.0, so it deletes
// characters later versions assigned, such as U+1E4D0; it keeps letters,
// marks, Nd and Nl numbers, connector punctuation (`_`, `‿`), `-` and space.
const sluggerStrip = new RegExp([
  String.raw`[\0-\x1F!-,\.\/:-@\[-\^\x60\{-\xA9\xAB-\xB4\xB6-\xB9\xBB-\xBF\xD7\xF7\u02C2-\u02C5\u02D2-\u02DF\u02E5-`,
  String.raw`\u02EB\u02ED\u02EF-\u02FF\u0375\u0378\u0379\u037E\u0380-\u0385\u0387\u038B\u038D\u03A2\u03F6\u0482\u0530`,
  String.raw`\u0557\u0558\u055A-\u055F\u0589-\u0590\u05BE\u05C0\u05C3\u05C6\u05C8-\u05CF\u05EB-\u05EE\u05F3-\u060F`,
  String.raw`\u061B-\u061F\u066A-\u066D\u06D4\u06DD\u06DE\u06E9\u06FD\u06FE\u0700-\u070F\u074B\u074C\u07B2-\u07BF`,
  String.raw`\u07F6-\u07F9\u07FB\u07FC\u07FE\u07FF\u082E-\u083F\u085C-\u085F\u086B-\u089F\u08B5\u08C8-\u08D2\u08E2`,
  String.raw`\u0964\u0965\u0970\u0984\u098D\u098E\u0991\u0992\u09A9\u09B1\u09B3-\u09B5\u09BA\u09BB\u09C5\u09C6\u09C9`,
  String.raw`\u09CA\u09CF-\u09D6\u09D8-\u09DB\u09DE\u09E4\u09E5\u09F2-\u09FB\u09FD\u09FF\u0A00\u0A04\u0A0B-\u0A0E`,
  String.raw`\u0A11\u0A12\u0A29\u0A31\u0A34\u0A37\u0A3A\u0A3B\u0A3D\u0A43-\u0A46\u0A49\u0A4A\u0A4E-\u0A50\u0A52-`,
  String.raw`\u0A58\u0A5D\u0A5F-\u0A65\u0A76-\u0A80\u0A84\u0A8E\u0A92\u0AA9\u0AB1\u0AB4\u0ABA\u0ABB\u0AC6\u0ACA\u0ACE`,
  String.raw`\u0ACF\u0AD1-\u0ADF\u0AE4\u0AE5\u0AF0-\u0AF8\u0B00\u0B04\u0B0D\u0B0E\u0B11\u0B12\u0B29\u0B31\u0B34\u0B3A`,
  String.raw`\u0B3B\u0B45\u0B46\u0B49\u0B4A\u0B4E-\u0B54\u0B58-\u0B5B\u0B5E\u0B64\u0B65\u0B70\u0B72-\u0B81\u0B84`,
  String.raw`\u0B8B-\u0B8D\u0B91\u0B96-\u0B98\u0B9B\u0B9D\u0BA0-\u0BA2\u0BA5-\u0BA7\u0BAB-\u0BAD\u0BBA-\u0BBD\u0BC3-`,
  String.raw`\u0BC5\u0BC9\u0BCE\u0BCF\u0BD1-\u0BD6\u0BD8-\u0BE5\u0BF0-\u0BFF\u0C0D\u0C11\u0C29\u0C3A-\u0C3C\u0C45`,
  String.raw`\u0C49\u0C4E-\u0C54\u0C57\u0C5B-\u0C5F\u0C64\u0C65\u0C70-\u0C7F\u0C84\u0C8D\u0C91\u0CA9\u0CB4\u0CBA`,
  String.raw`\u0CBB\u0CC5\u0CC9\u0CCE-\u0CD4\u0CD7-\u0CDD\u0CDF\u0CE4\u0CE5\u0CF0\u0CF3-\u0CFF\u0D0D\u0D11\u0D45`,
  String.raw`\u0D49\u0D4F-\u0D53\u0D58-\u0D5E\u0D64\u0D65\u0D70-\u0D79\u0D80\u0D84\u0D97-\u0D99\u0DB2\u0DBC\u0DBE`,
  String.raw`\u0DBF\u0DC7-\u0DC9\u0DCB-\u0DCE\u0DD5\u0DD7\u0DE0-\u0DE5\u0DF0\u0DF1\u0DF4-\u0E00\u0E3B-\u0E3F\u0E4F`,
  String.raw`\u0E5A-\u0E80\u0E83\u0E85\u0E8B\u0EA4\u0EA6\u0EBE\u0EBF\u0EC5\u0EC7\u0ECE\u0ECF\u0EDA\u0EDB\u0EE0-\u0EFF`,
  String.raw`\u0F01-\u0F17\u0F1A-\u0F1F\u0F2A-\u0F34\u0F36\u0F38\u0F3A-\u0F3D\u0F48\u0F6D-\u0F70\u0F85\u0F98\u0FBD-`,
  String.raw`\u0FC5\u0FC7-\u0FFF\u104A-\u104F\u109E\u109F\u10C6\u10C8-\u10CC\u10CE\u10CF\u10FB\u1249\u124E\u124F`,
  String.raw`\u1257\u1259\u125E\u125F\u1289\u128E\u128F\u12B1\u12B6\u12B7\u12BF\u12C1\u12C6\u12C7\u12D7\u1311\u1316`,
  String.raw`\u1317\u135B\u135C\u1360-\u137F\u1390-\u139F\u13F6\u13F7\u13FE-\u1400\u166D\u166E\u1680\u169B-\u169F`,
  String.raw`\u16EB-\u16ED\u16F9-\u16FF\u170D\u1715-\u171F\u1735-\u173F\u1754-\u175F\u176D\u1771\u1774-\u177F\u17D4-`,
  String.raw`\u17D6\u17D8-\u17DB\u17DE\u17DF\u17EA-\u180A\u180E\u180F\u181A-\u181F\u1879-\u187F\u18AB-\u18AF\u18F6-`,
  String.raw`\u18FF\u191F\u192C-\u192F\u193C-\u1945\u196E\u196F\u1975-\u197F\u19AC-\u19AF\u19CA-\u19CF\u19DA-\u19FF`,
  String.raw`\u1A1C-\u1A1F\u1A5F\u1A7D\u1A7E\u1A8A-\u1A8F\u1A9A-\u1AA6\u1AA8-\u1AAF\u1AC1-\u1AFF\u1B4C-\u1B4F\u1B5A-`,
  String.raw`\u1B6A\u1B74-\u1B7F\u1BF4-\u1BFF\u1C38-\u1C3F\u1C4A-\u1C4C\u1C7E\u1C7F\u1C89-\u1C8F\u1CBB\u1CBC\u1CC0-`,
  String.raw`\u1CCF\u1CD3\u1CFB-\u1CFF\u1DFA\u1F16\u1F17\u1F1E\u1F1F\u1F46\u1F47\u1F4E\u1F4F\u1F58\u1F5A\u1F5C\u1F5E`,
  String.raw`\u1F7E\u1F7F\u1FB5\u1FBD\u1FBF-\u1FC1\u1FC5\u1FCD-\u1FCF\u1FD4\u1FD5\u1FDC-\u1FDF\u1FED-\u1FF1\u1FF5`,
  String.raw`\u1FFD-\u203E\u2041-\u2053\u2055-\u2070\u2072-\u207E\u2080-\u208F\u209D-\u20CF\u20F1-\u2101\u2103-\u2106`,
  String.raw`\u2108\u2109\u2114\u2116-\u2118\u211E-\u2123\u2125\u2127\u2129\u212E\u213A\u213B\u2140-\u2144\u214A-`,
  String.raw`\u214D\u214F-\u215F\u2189-\u24B5\u24EA-\u2BFF\u2C2F\u2C5F\u2CE5-\u2CEA\u2CF4-\u2CFF\u2D26\u2D28-\u2D2C`,
  String.raw`\u2D2E\u2D2F\u2D68-\u2D6E\u2D70-\u2D7E\u2D97-\u2D9F\u2DA7\u2DAF\u2DB7\u2DBF\u2DC7\u2DCF\u2DD7\u2DDF`,
  String.raw`\u2E00-\u2E2E\u2E30-\u3004\u3008-\u3020\u3030\u3036\u3037\u303D-\u3040\u3097\u3098\u309B\u309C\u30A0`,
  String.raw`\u30FB\u3100-\u3104\u3130\u318F-\u319F\u31C0-\u31EF\u3200-\u33FF\u4DC0-\u4DFF\u9FFD-\u9FFF\uA48D-\uA4CF`,
  String.raw`\uA4FE\uA4FF\uA60D-\uA60F\uA62C-\uA63F\uA673\uA67E\uA6F2-\uA716\uA720\uA721\uA789\uA78A\uA7C0\uA7C1`,
  String.raw`\uA7CB-\uA7F4\uA828-\uA82B\uA82D-\uA83F\uA874-\uA87F\uA8C6-\uA8CF\uA8DA-\uA8DF\uA8F8-\uA8FA\uA8FC\uA92E`,
  String.raw`\uA92F\uA954-\uA95F\uA97D-\uA97F\uA9C1-\uA9CE\uA9DA-\uA9DF\uA9FF\uAA37-\uAA3F\uAA4E\uAA4F\uAA5A-\uAA5F`,
  String.raw`\uAA77-\uAA79\uAAC3-\uAADA\uAADE\uAADF\uAAF0\uAAF1\uAAF7-\uAB00\uAB07\uAB08\uAB0F\uAB10\uAB17-\uAB1F`,
  String.raw`\uAB27\uAB2F\uAB5B\uAB6A-\uAB6F\uABEB\uABEE\uABEF\uABFA-\uABFF\uD7A4-\uD7AF\uD7C7-\uD7CA\uD7FC-\uD7FF`,
  String.raw`\uE000-\uF8FF\uFA6E\uFA6F\uFADA-\uFAFF\uFB07-\uFB12\uFB18-\uFB1C\uFB29\uFB37\uFB3D\uFB3F\uFB42\uFB45`,
  String.raw`\uFBB2-\uFBD2\uFD3E-\uFD4F\uFD90\uFD91\uFDC8-\uFDEF\uFDFC-\uFDFF\uFE10-\uFE1F\uFE30-\uFE32\uFE35-\uFE4C`,
  String.raw`\uFE50-\uFE6F\uFE75\uFEFD-\uFF0F\uFF1A-\uFF20\uFF3B-\uFF3E\uFF40\uFF5B-\uFF65\uFFBF-\uFFC1\uFFC8\uFFC9`,
  String.raw`\uFFD0\uFFD1\uFFD8\uFFD9\uFFDD-\uFFFF]|\uD800[\uDC0C\uDC27\uDC3B\uDC3E\uDC4E\uDC4F\uDC5E-\uDC7F\uDCFB-`,
  String.raw`\uDD3F\uDD75-\uDDFC\uDDFE-\uDE7F\uDE9D-\uDE9F\uDED1-\uDEDF\uDEE1-\uDEFF\uDF20-\uDF2C\uDF4B-\uDF4F\uDF7B-`,
  String.raw`\uDF7F\uDF9E\uDF9F\uDFC4-\uDFC7\uDFD0\uDFD6-\uDFFF]|\uD801[\uDC9E\uDC9F\uDCAA-\uDCAF\uDCD4-\uDCD7\uDCFC-`,
  String.raw`\uDCFF\uDD28-\uDD2F\uDD64-\uDDFF\uDF37-\uDF3F\uDF56-\uDF5F\uDF68-\uDFFF]|\uD802[\uDC06\uDC07\uDC09\uDC36`,
  String.raw`\uDC39-\uDC3B\uDC3D\uDC3E\uDC56-\uDC5F\uDC77-\uDC7F\uDC9F-\uDCDF\uDCF3\uDCF6-\uDCFF\uDD16-\uDD1F\uDD3A-`,
  String.raw`\uDD7F\uDDB8-\uDDBD\uDDC0-\uDDFF\uDE04\uDE07-\uDE0B\uDE14\uDE18\uDE36\uDE37\uDE3B-\uDE3E\uDE40-\uDE5F`,
  String.raw`\uDE7D-\uDE7F\uDE9D-\uDEBF\uDEC8\uDEE7-\uDEFF\uDF36-\uDF3F\uDF56-\uDF5F\uDF73-\uDF7F\uDF92-\uDFFF]|`,
  String.raw`\uD803[\uDC49-\uDC7F\uDCB3-\uDCBF\uDCF3-\uDCFF\uDD28-\uDD2F\uDD3A-\uDE7F\uDEAA\uDEAD-\uDEAF\uDEB2-\uDEFF`,
  String.raw`\uDF1D-\uDF26\uDF28-\uDF2F\uDF51-\uDFAF\uDFC5-\uDFDF\uDFF7-\uDFFF]|\uD804[\uDC47-\uDC65\uDC70-\uDC7E`,
  String.raw`\uDCBB-\uDCCF\uDCE9-\uDCEF\uDCFA-\uDCFF\uDD35\uDD40-\uDD43\uDD48-\uDD4F\uDD74\uDD75\uDD77-\uDD7F\uDDC5-`,
  String.raw`\uDDC8\uDDCD\uDDDB\uDDDD-\uDDFF\uDE12\uDE38-\uDE3D\uDE3F-\uDE7F\uDE87\uDE89\uDE8E\uDE9E\uDEA9-\uDEAF`,
  String.raw`\uDEEB-\uDEEF\uDEFA-\uDEFF\uDF04\uDF0D\uDF0E\uDF11\uDF12\uDF29\uDF31\uDF34\uDF3A\uDF45\uDF46\uDF49\uDF4A`,
  String.raw`\uDF4E\uDF4F\uDF51-\uDF56\uDF58-\uDF5C\uDF64\uDF65\uDF6D-\uDF6F\uDF75-\uDFFF]|\uD805[\uDC4B-\uDC4F`,
  String.raw`\uDC5A-\uDC5D\uDC62-\uDC7F\uDCC6\uDCC8-\uDCCF\uDCDA-\uDD7F\uDDB6\uDDB7\uDDC1-\uDDD7\uDDDE-\uDDFF\uDE41-`,
  String.raw`\uDE43\uDE45-\uDE4F\uDE5A-\uDE7F\uDEB9-\uDEBF\uDECA-\uDEFF\uDF1B\uDF1C\uDF2C-\uDF2F\uDF3A-\uDFFF]|`,
  String.raw`\uD806[\uDC3B-\uDC9F\uDCEA-\uDCFE\uDD07\uDD08\uDD0A\uDD0B\uDD14\uDD17\uDD36\uDD39\uDD3A\uDD44-\uDD4F`,
  String.raw`\uDD5A-\uDD9F\uDDA8\uDDA9\uDDD8\uDDD9\uDDE2\uDDE5-\uDDFF\uDE3F-\uDE46\uDE48-\uDE4F\uDE9A-\uDE9C\uDE9E-`,
  String.raw`\uDEBF\uDEF9-\uDFFF]|\uD807[\uDC09\uDC37\uDC41-\uDC4F\uDC5A-\uDC71\uDC90\uDC91\uDCA8\uDCB7-\uDCFF\uDD07`,
  String.raw`\uDD0A\uDD37-\uDD39\uDD3B\uDD3E\uDD48-\uDD4F\uDD5A-\uDD5F\uDD66\uDD69\uDD8F\uDD92\uDD99-\uDD9F\uDDAA-`,
  String.raw`\uDEDF\uDEF7-\uDFAF\uDFB1-\uDFFF]|\uD808[\uDF9A-\uDFFF]|\uD809[\uDC6F-\uDC7F\uDD44-\uDFFF]|[\uD80A\uD80B`,
  String.raw`\uD80E-\uD810\uD812-\uD819\uD824-\uD82B\uD82D\uD82E\uD830-\uD833\uD837\uD839\uD83D\uD83F\uD87B-\uD87D`,
  String.raw`\uD87F\uD885-\uDB3F\uDB41-\uDBFF][\uDC00-\uDFFF]|\uD80D[\uDC2F-\uDFFF]|\uD811[\uDE47-\uDFFF]|\uD81A[`,
  String.raw`\uDE39-\uDE3F\uDE5F\uDE6A-\uDECF\uDEEE\uDEEF\uDEF5-\uDEFF\uDF37-\uDF3F\uDF44-\uDF4F\uDF5A-\uDF62\uDF78-`,
  String.raw`\uDF7C\uDF90-\uDFFF]|\uD81B[\uDC00-\uDE3F\uDE80-\uDEFF\uDF4B-\uDF4E\uDF88-\uDF8E\uDFA0-\uDFDF\uDFE2`,
  String.raw`\uDFE5-\uDFEF\uDFF2-\uDFFF]|\uD821[\uDFF8-\uDFFF]|\uD823[\uDCD6-\uDCFF\uDD09-\uDFFF]|\uD82C[\uDD1F-`,
  String.raw`\uDD4F\uDD53-\uDD63\uDD68-\uDD6F\uDEFC-\uDFFF]|\uD82F[\uDC6B-\uDC6F\uDC7D-\uDC7F\uDC89-\uDC8F\uDC9A-`,
  String.raw`\uDC9C\uDC9F-\uDFFF]|\uD834[\uDC00-\uDD64\uDD6A-\uDD6C\uDD73-\uDD7A\uDD83\uDD84\uDD8C-\uDDA9\uDDAE-`,
  String.raw`\uDE41\uDE45-\uDFFF]|\uD835[\uDC55\uDC9D\uDCA0\uDCA1\uDCA3\uDCA4\uDCA7\uDCA8\uDCAD\uDCBA\uDCBC\uDCC4`,
  String.raw`\uDD06\uDD0B\uDD0C\uDD15\uDD1D\uDD3A\uDD3F\uDD45\uDD47-\uDD49\uDD51\uDEA6\uDEA7\uDEC1\uDEDB\uDEFB\uDF15`,
  String.raw`\uDF35\uDF4F\uDF6F\uDF89\uDFA9\uDFC3\uDFCC\uDFCD]|\uD836[\uDC00-\uDDFF\uDE37-\uDE3A\uDE6D-\uDE74\uDE76-`,
  String.raw`\uDE83\uDE85-\uDE9A\uDEA0\uDEB0-\uDFFF]|\uD838[\uDC07\uDC19\uDC1A\uDC22\uDC25\uDC2B-\uDCFF\uDD2D-\uDD2F`,
  String.raw`\uDD3E\uDD3F\uDD4A-\uDD4D\uDD4F-\uDEBF\uDEFA-\uDFFF]|\uD83A[\uDCC5-\uDCCF\uDCD7-\uDCFF\uDD4C-\uDD4F`,
  String.raw`\uDD5A-\uDFFF]|\uD83B[\uDC00-\uDDFF\uDE04\uDE20\uDE23\uDE25\uDE26\uDE28\uDE33\uDE38\uDE3A\uDE3C-\uDE41`,
  String.raw`\uDE43-\uDE46\uDE48\uDE4A\uDE4C\uDE50\uDE53\uDE55\uDE56\uDE58\uDE5A\uDE5C\uDE5E\uDE60\uDE63\uDE65\uDE66`,
  String.raw`\uDE6B\uDE73\uDE78\uDE7D\uDE7F\uDE8A\uDE9C-\uDEA0\uDEA4\uDEAA\uDEBC-\uDFFF]|\uD83C[\uDC00-\uDD2F\uDD4A-`,
  String.raw`\uDD4F\uDD6A-\uDD6F\uDD8A-\uDFFF]|\uD83E[\uDC00-\uDFEF\uDFFA-\uDFFF]|\uD869[\uDEDE-\uDEFF]|\uD86D[`,
  String.raw`\uDF35-\uDF3F]|\uD86E[\uDC1E\uDC1F]|\uD873[\uDEA2-\uDEAF]|\uD87A[\uDFE1-\uDFFF]|\uD87E[\uDE1E-\uDFFF]|`,
  String.raw`\uD884[\uDF4B-\uDFFF]|\uDB40[\uDC00-\uDCFF\uDDF0-\uDFFF]`,
].join(''), 'g');
const slug = (text) => text.toLowerCase().replace(sluggerStrip, '').replace(/ /g, '-');

// Each distinct Markdown source is parsed once; link validation and prose
// checks reuse the result.
const parsedMarkdown = new Map();
function markdownDocument(text) {
  if (parsedMarkdown.has(text)) return parsedMarkdown.get(text);
  const blocks = new BlockParser().parse(text);
  // GitHub renders a footnote definition only when a `[^label]` somewhere in
  // the source refers to it, even one inside an unrendered definition or the
  // definition itself; the first definition of a label wins. Rendered
  // definitions are numbered from 1 in first-reference order, a reference
  // renders as its definition's number, and they move to the end of the
  // document in that order. So every block is parsed in source order,
  // recording its links and heading parts under its nearest footnote
  // definition (or the body), and only the body and the rendered definitions
  // contribute links and anchors.
  const body = [];
  const groups = new Map();
  const definitionsByLabel = new Map();
  const footnoteReferences = [];
  const pending = [[blocks.document, null]];
  while (pending.length) {
    const [node, enclosing] = pending.pop();
    const owner = node.type === 'footnote' ? node : enclosing;
    if (node.type === 'footnote') {
      groups.set(node, []);
      if (!definitionsByLabel.has(node.label)) definitionsByLabel.set(node.label, node);
    }
    for (let index = node.children.length - 1; index >= 0; index--) pending.push([node.children[index], owner]);
    const entries = owner ? groups.get(owner) : body;
    if (node.type === 'table') {
      // Each cell is parsed alone; cells past the header's count are not rendered.
      const links = [];
      for (const row of node.content.split('\n').slice(0, -1)) {
        for (const cell of tableCells(row).slice(0, node.columns)) {
          inlineReferences(parseInline(cell, blocks.references), links, footnoteReferences);
        }
      }
      entries.push({ links, heading: null });
      continue;
    }
    if (node.type !== 'heading' && node.type !== 'paragraph') continue;
    const links = [];
    const inline = parseInline(node.content.trim(), blocks.references);
    inlineReferences(inline, links, footnoteReferences);
    entries.push({ links, heading: node.type === 'heading' ? inline : null });
  }
  const numbers = new Map();
  for (const label of footnoteReferences) {
    if (definitionsByLabel.has(label) && !numbers.has(label)) numbers.set(label, numbers.size + 1);
  }
  const rendered = [body];
  for (const label of numbers.keys()) rendered.push(groups.get(definitionsByLabel.get(label)));
  const links = [];
  // github-slugger's Slugger: a repeated slug takes the next `-N` suffix not
  // already issued in the document, so headings `A`, `A-1`, `A` become `a`,
  // `a-1`, `a-2`.
  const occurrences = new Map();
  const ids = new Set();
  for (const entries of rendered) {
    for (const entry of entries) {
      for (const link of entry.links) links.push(link);
      if (entry.heading === null) continue;
      const base = slug(renderInline(entry.heading, numbers));
      let id = base;
      while (occurrences.has(id)) {
        occurrences.set(base, occurrences.get(base) + 1);
        id = `${base}-${occurrences.get(base)}`;
      }
      occurrences.set(id, 0);
      ids.add(id);
    }
  }
  const prose = text.split(/\r\n|\n|\r/).map((line, index) => (blocks.codeLines.has(index) ? '' : line)).join('\n');
  const document = { links, definitions: blocks.definitions, ids, prose };
  parsedMarkdown.set(text, document);
  return document;
}

// Markdown source with every code block line blanked and line numbers kept.
const withoutCode = (text) => markdownDocument(text).prose;

// Requirements an archived delta promises must appear in the baseline, except
// the ones a REMOVED section retires.
function archivedRequirements(spec) {
  const requirements = [];
  let removed = false;
  for (const line of spec.split(/\r?\n/)) {
    const section = line.match(/^##\s+(ADDED|MODIFIED|REMOVED|RENAMED)\s+Requirements\s*$/i);
    if (section) { removed = section[1].toUpperCase() === 'REMOVED'; continue; }
    if (/^##\s+/.test(line)) { removed = false; continue; }
    const heading = line.match(/^### Requirement:\s*(.+)$/);
    if (heading && !removed) requirements.push(heading[1]);
  }
  return requirements;
}

// Requirements a delta retires in its REMOVED section.
function retiredRequirements(spec) {
  const requirements = [];
  let removed = false;
  for (const line of spec.split(/\r?\n/)) {
    const section = line.match(/^##\s+(ADDED|MODIFIED|REMOVED|RENAMED)\s+Requirements\s*$/i);
    if (section) { removed = section[1].toUpperCase() === 'REMOVED'; continue; }
    if (/^##\s+/.test(line)) { removed = false; continue; }
    const heading = line.match(/^### Requirement:\s*(.+)$/);
    if (heading && removed) requirements.push(heading[1]);
  }
  return requirements;
}

const files = await walk(root);
const markdownFiles = files.filter((file) => file.endsWith('.md'));
const texts = new Map(await Promise.all(markdownFiles.map(async (file) => [file, await readFile(file, 'utf8')])));
let links = 0;

for (const [file, markdown] of texts) {
  const document = markdownDocument(markdown);
  for (const target of [...document.links, ...document.definitions]) {
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(target)) continue;
    const hashIndex = target.indexOf('#');
    const encodedPath = hashIndex < 0 ? target : target.slice(0, hashIndex);
    const encodedAnchor = hashIndex < 0 ? '' : target.slice(hashIndex + 1);
    let localPath;
    let anchor;
    try {
      localPath = decodeURIComponent(encodedPath.split('?')[0]);
      anchor = decodeURIComponent(encodedAnchor);
    } catch {
      fail(`${relative(file)}: invalid encoded link ${target}`);
      continue;
    }
    const destination = localPath
      ? path.resolve(localPath.startsWith('/') ? root : path.dirname(file), localPath.replace(/^\//, ''))
      : file;
    const rel = path.relative(root, destination);
    if (rel === '..' || rel.startsWith(`..${path.sep}`) || path.isAbsolute(rel)) {
      fail(`${relative(file)}: link escapes repository: ${target}`);
      continue;
    }
    links++;
    if (!await exists(destination)) {
      fail(`${relative(file)}: missing local link ${target}`);
    } else if (anchor && texts.has(destination)) {
      if (!markdownDocument(texts.get(destination)).ids.has(anchor)) fail(`${relative(file)}: missing Markdown anchor ${target}`);
    }
  }
}

const plan = JSON.parse(await read('docs/plan.json'));
const optionalPlanning = await loadOptionalPlanning(root, plan, expectedCapabilities);
for (const error of optionalPlanning.errors) fail(error);

// Fixture registrations locate cases; only the acceptance manifest binds them
// to product capabilities. Fixture labels and suite names do not imply a binding.
const fixturePathsBySuite = new Map();
const nonempty = (value) => typeof value === 'string' && value.trim().length > 0;
const evalManifestPath = 'fixtures/evaluation/manifest.json';
const evalManifestStat = await exists(path.join(root, evalManifestPath));
if (!evalManifestStat?.isFile()) {
  fail(`${evalManifestPath}: required evaluation fixture manifest is missing`);
} else {
  let evalManifest;
  try { evalManifest = JSON.parse(await read(evalManifestPath)); }
  catch (error) { fail(`${evalManifestPath}: ${error.message}`); }
  if (evalManifest !== undefined) {
    if (evalManifest?.format !== 'mneme.evaluation-fixtures' || evalManifest.version !== 1 || !Array.isArray(evalManifest.fixtures)) {
      fail(`${evalManifestPath}: invalid evaluation fixture manifest envelope`);
    } else {
      for (const entry of evalManifest.fixtures) {
        if (!entry || typeof entry.suite !== 'string' || !entry.suite.trim()
          || typeof entry.path !== 'string' || !entry.path.trim()) {
          fail(`${evalManifestPath}: fixture entry must declare non-empty suite and path`);
          continue;
        }
        const fixtureFile = path.join(root, 'fixtures/evaluation', entry.path);
        const relFixture = path.relative(path.join(root, 'fixtures/evaluation'), fixtureFile);
        if (relFixture === '..' || relFixture.startsWith(`..${path.sep}`) || path.isAbsolute(relFixture)) {
          fail(`${evalManifestPath}: fixture path escapes fixtures/evaluation: ${entry.path}`);
          continue;
        }
        if (!(await exists(fixtureFile))?.isFile()) {
          fail(`${evalManifestPath}: missing fixture file fixtures/evaluation/${entry.path} for suite ${entry.suite}`);
          continue;
        }
        if (entry.capabilities !== undefined
          && (!Array.isArray(entry.capabilities) || !entry.capabilities.every(nonempty))) {
          fail(`${evalManifestPath}: fixture entry ${entry.id ?? entry.suite} has invalid capabilities list`);
        }
        const paths = fixturePathsBySuite.get(entry.suite) ?? [];
        paths.push(relative(fixtureFile));
        fixturePathsBySuite.set(entry.suite, paths);
      }
    }
  }
}

// Check that declared IDs resolve to actual fixtures. The evaluator owns runner
// recognition, exact case coverage, and whether the cases pass.
const fixtureCasesBySuite = new Map();
async function fixtureCaseIds(suite) {
  if (fixtureCasesBySuite.has(suite)) return fixtureCasesBySuite.get(suite);
  const ids = new Set();
  for (const file of fixturePathsBySuite.get(suite)) {
    try {
      const fixture = JSON.parse(await read(file));
      if (fixture?.format !== 'mneme.fixture-file' || fixture.version !== 1
        || fixture.suite !== suite || !Array.isArray(fixture.cases)) {
        fail(`${file}: invalid fixture envelope for suite ${suite}`);
        continue;
      }
      for (const entry of fixture.cases) ids.add(entry?.id);
    } catch (error) {
      fail(`${file}: ${error.message}`);
    }
  }
  fixtureCasesBySuite.set(suite, ids);
  return ids;
}

const requiredCapsPath = 'acceptance/required-capabilities.json';
const acceptanceByCapability = new Map();
if ((await exists(path.join(root, requiredCapsPath)))?.isFile()) {
  let requiredCaps;
  try { requiredCaps = JSON.parse(await read(requiredCapsPath)); }
  catch (error) { fail(`${requiredCapsPath}: ${error.message}`); }
  if (requiredCaps !== undefined) {
    if (requiredCaps?.format !== 'mneme.required-capabilities' || requiredCaps.version !== 1 || !Array.isArray(requiredCaps.capabilities)) {
      fail(`${requiredCapsPath}: invalid required-capabilities envelope`);
    } else {
      for (const entry of requiredCaps.capabilities) {
        if (!nonempty(entry?.capability) || !nonempty(entry.change)) {
          fail(`${requiredCapsPath}: each binding must name a capability and change`);
          continue;
        }
        const { capability, change, suites, cases } = entry;
        const label = `${requiredCapsPath}: capability ${capability}`;
        if (acceptanceByCapability.has(capability)) fail(`${label} has duplicate bindings`);
        acceptanceByCapability.set(capability, change);
        if (!Array.isArray(suites) || !suites.length || !suites.every(nonempty)
          || new Set(suites).size !== suites.length) {
          fail(`${label} must name at least one required suite without duplicates`);
          continue;
        }
        if (!cases || typeof cases !== 'object' || Array.isArray(cases)
          || Object.keys(cases).some((suite) => !suites.includes(suite))) {
          fail(`${label} must declare cases keyed by its required suites only`);
          continue;
        }
        for (const suite of suites) {
          if (!fixturePathsBySuite.has(suite)) {
            fail(`${label} references unregistered suite ${suite}`);
            continue;
          }
          const ids = cases[suite];
          if (!Object.hasOwn(cases, suite) || !Array.isArray(ids) || !ids.length
            || !ids.every(nonempty) || new Set(ids).size !== ids.length) {
            fail(`${label} suite ${suite} must declare at least one case ID without duplicates`);
            continue;
          }
          const fixtureIds = await fixtureCaseIds(suite);
          for (const id of ids) {
            if (!fixtureIds.has(id)) fail(`${label} suite ${suite} references missing fixture case ${id}`);
          }
        }
      }
    }
  }
}

if (plan.formatVersion !== 1) fail('docs/plan.json: unsupported formatVersion');
if (!['proposal-only', 'active', 'complete'].includes(plan.state)) fail('docs/plan.json: unsupported state');
const changes = new Map();
const capabilities = new Set();
const productCapabilities = new Set();
for (const change of plan.changes) {
  if (changes.has(change.id)) fail(`Duplicate change ID: ${change.id}`);
  if (capabilities.has(change.capability)) fail(`Duplicate capability owner: ${change.capability}`);
  if (!/^[a-z][a-z0-9-]*$/.test(change.id) || !/^[a-z][a-z0-9-]*$/.test(change.capability)) {
    fail(`Invalid change or capability name: ${change.id}`);
  }
  if (!Array.isArray(change.dependencies)) fail(`${change.id}: dependencies must be an array`);
  if (change.kind !== undefined && change.kind !== 'tooling') {
    fail(`${change.id}: unsupported kind ${JSON.stringify(change.kind)}`);
  }
  if (change.graduatedFrom !== undefined && change.graduatedFrom !== 'experiments') {
    fail(`${change.id}: unsupported graduatedFrom ${JSON.stringify(change.graduatedFrom)}`);
  }
  const status = change.status === undefined ? 'planned' : change.status;
  if (!['planned', 'in_progress', 'implemented'].includes(status)) fail(`${change.id}: unsupported status ${status}`);
  if (plan.state === 'proposal-only' && status !== 'planned') {
    fail(`${change.id}: proposal-only plan requires planned status`);
  }
  if (plan.state === 'complete' && status !== 'implemented') {
    fail(`${change.id}: complete plan requires implemented status`);
  }
  if (change.kind !== 'tooling' && (status === 'implemented' || change.graduatedFrom === 'experiments')) {
    if (acceptanceByCapability.get(change.capability) !== change.id) {
      fail(`${change.id}: capability ${change.capability} requires an explicit suite/case binding for its owning change in ${requiredCapsPath}`);
    }
  }
  changes.set(change.id, change);
  capabilities.add(change.capability);
  // A `"kind": "tooling"` entry is assurance or lint tooling, not a product
  // capability, so it never counts as planned product scope.
  if (change.kind !== 'tooling') productCapabilities.add(change.capability);
}

// Status prose must agree with docs/plan.json: a complete plan cannot be
// described as work that remains open, a plan with pending changes cannot be
// described as fully implemented, and a stated count of planned capabilities
// must be the plan's product capability count.
const statusFiles = ['README.md', 'AGENTS.md', 'openspec/config.yaml', 'openspec/specs/README.md'];
const numberWords = new Map([
  ['zero', 0], ['one', 1], ['two', 2], ['three', 3], ['four', 4], ['five', 5], ['six', 6],
  ['seven', 7], ['eight', 8], ['nine', 9], ['ten', 10], ['eleven', 11], ['twelve', 12],
  ['thirteen', 13], ['fourteen', 14], ['fifteen', 15], ['sixteen', 16], ['seventeen', 17],
  ['eighteen', 18], ['nineteen', 19], ['twenty', 20],
]);
const openClaims = [
  /\b(?:remain|remains|remaining)\s+(?:active|open|unimplemented|incomplete|intended|planned)\b/i,
  /\bstill\s+(?:active|open|unimplemented|incomplete|intended|planned)\b/i,
  /\bcapabilit(?:y|ies)\s+(?:are|is|remain|remains)\s+active\b/i,
  /\bnot\s+yet\s+implemented\b/i,
  /\b(?:is|are)\s+not\s+implemented\b/i,
  /\b(?:required\s+)?suites\s+(?:are|remain)\s+(?:absent|missing)\b/i,
];
// A stated total of planned capabilities must be the plan's product count, and
// only a complete plan may call that scope complete.
const allCompleteClaim = /\ball\s+([a-z]+|\d+)\s+(?:planned\s+|product\s+)?capabilities\s+(?:are|is)\s+(?:complete|implemented)\b/i;
const excerpt = (text, match) => text
  .slice(Math.max(0, match.index - 40), match.index + match[0].length + 40)
  .replace(/\s+/g, ' ').trim();
for (const file of statusFiles) {
  if (!await exists(path.join(root, file))) continue;
  const text = await read(file);
  const prose = file.endsWith('.md') ? withoutCode(text) : text;
  if (plan.state === 'complete') {
    const reported = [];
    for (const claim of openClaims) {
      for (const match of prose.matchAll(new RegExp(claim.source, `${claim.flags}g`))) {
        // Overlapping patterns describe one sentence; report it once.
        if (reported.some((index) => Math.abs(index - match.index) <= 40)) continue;
        reported.push(match.index);
        fail(`${file}: status prose contradicts docs/plan.json (state complete): "${excerpt(prose, match)}"`);
      }
    }
  }
  const claim = prose.match(allCompleteClaim);
  if (claim) {
    const stated = numberWords.get(claim[1].toLowerCase()) ?? (/^\d+$/.test(claim[1]) ? Number(claim[1]) : null);
    if (plan.state !== 'complete') {
      fail(`${file}: status prose claims every capability is implemented while docs/plan.json is ${plan.state}`);
    } else if (stated !== null && stated !== productCapabilities.size) {
      const productCount = productCapabilities.size === 1 ? '1 product capability' : `${productCapabilities.size} product capabilities`;
      fail(`${file}: status prose claims ${claim[1]} planned capabilities but docs/plan.json has ${productCount}`);
    }
  }
}

// Prose totals restate docs/plan.json, docs/experiments.json and the engine
// pin. A stated total must be the current one, and only a complete plan may be
// called complete; prose that links the source instead never goes stale.
const toolingChanges = plan.changes.filter((change) => change.kind === 'tooling').length;
// An untrusted optional inventory already failed above; its total is unknown.
const experimentChanges = optionalPlanning.trusted ? optionalPlanning.optional.size : null;
const tensWords = ['twenty', 'thirty', 'forty', 'fifty', 'sixty', 'seventy', 'eighty', 'ninety'];
function statedNumber(word) {
  const lower = word.toLowerCase();
  if (/^\d+$/.test(lower)) return Number(lower);
  if (numberWords.has(lower)) return numberWords.get(lower);
  const [tens, unit] = lower.split('-');
  const tensIndex = tensWords.indexOf(tens);
  if (tensIndex < 0) return null;
  const unitValue = unit === undefined ? 0 : numberWords.get(unit);
  return unitValue !== undefined && unitValue < 10 ? 20 + 10 * tensIndex + unitValue : null;
}
const numeral = String.raw`(\d+|[a-z]+(?:-[a-z]+)?)`;
const totalClaims = [
  [String.raw`${numeral} changes \(\s*${numeral} product capabilit`, plan.changes.length, 'changes in docs/plan.json'],
  [String.raw`${numeral} product capabilit(?:y|ies)\b`, productCapabilities.size, 'product capabilities in docs/plan.json'],
  [String.raw`${numeral} tooling capabilit(?:y|ies)\b`, toolingChanges, 'tooling capabilities in docs/plan.json'],
  [String.raw`${numeral} optional experiments?\b`, experimentChanges, 'changes in docs/experiments.json'],
  [String.raw`${numeral} (?:headless )?(?:backend|engine) (?:libraries|crates)\b`, CORE_CRATES.length, 'pinned engine crates'],
].map(([source, expected, owner]) => ({ pattern: new RegExp(String.raw`\b${source}`, 'gi'), expected, owner }));
const planCompleteClaim = /\b(?:current|admitted)\s+plan\s+(?:is\s+)?complete\b|\bcomplete\s+for\s+the\s+admitted\s+plan\b/gi;
const totalFiles = [
  'README.md', 'AGENTS.md', 'development.md', 'prompts/implement-mneme.md', 'skills/mneme/SKILL.md',
  'docs/architecture.md', 'docs/reuse.md', 'docs/roadmap.md', 'docs/implementation-loop.md',
  'docs/implementation-coverage.md', 'openspec/specs/README.md',
];
for (const file of totalFiles) {
  if (!await exists(path.join(root, file))) continue;
  const prose = withoutCode(await read(file));
  const lineOf = (index) => prose.slice(0, index).split('\n').length;
  for (const { pattern, expected, owner } of totalClaims) {
    if (expected === null) continue;
    for (const match of prose.matchAll(pattern)) {
      const stated = statedNumber(match[1]);
      if (stated !== null && stated !== expected) {
        fail(`${file}:${lineOf(match.index)}: states "${match[0]}" but there are ${expected} ${owner}; link the source instead of restating its total`);
      }
    }
  }
  if (plan.state !== 'complete') {
    for (const match of prose.matchAll(planCompleteClaim)) {
      fail(`${file}:${lineOf(match.index)}: "${match[0]}" contradicts docs/plan.json (state ${plan.state})`);
    }
  }
}

const visiting = new Set();
const visited = new Set();
function visit(id, chain = []) {
  if (!changes.has(id)) { fail(`Unknown dependency: ${[...chain, id].join(' -> ')}`); return; }
  if (visiting.has(id)) { fail(`Dependency cycle: ${[...chain, id].join(' -> ')}`); return; }
  if (visited.has(id)) return;
  visiting.add(id);
  for (const dependency of changes.get(id).dependencies ?? []) visit(dependency, [...chain, id]);
  visiting.delete(id);
  visited.add(id);
}
for (const id of changes.keys()) visit(id);

const changeRoot = path.join(root, 'openspec/changes');
const archiveEntries = await directoryEntries(root, 'openspec/changes/archive');
const optionalPaths = new Set();
const optionalBaselines = new Set();
if (optionalPlanning.trusted) {
  for (const change of optionalPlanning.optional.values()) {
    const audit = await auditOptionalChange(root, change, archiveEntries);
    for (const error of audit.errors) fail(error);
    if (!audit.errors.length && audit.base) {
      optionalPaths.add(audit.base);
      if (change.status === 'implemented') {
        optionalBaselines.add(`openspec/specs/${change.capability}/spec.md`);
      }
    }
  }
}
for (const entry of await readdir(changeRoot, { withFileTypes: true })) {
  if (entry.name !== 'archive' && !changes.has(entry.name)
    && !optionalPaths.has(`openspec/changes/${entry.name}`)) {
    fail(`Unlisted active change: ${entry.name}`);
  }
}

// A later archived change may retire a requirement an earlier one added. The
// baseline then no longer carries it, so the earlier archive's promise is
// exempt for exactly the requirements an archived REMOVED section names.
const retiredByCapability = new Map();
for (const file of files) {
  const match = relative(file).match(/^openspec\/changes\/archive\/[^/]+\/specs\/([a-z][a-z0-9-]*)\/spec\.md$/);
  if (!match) continue;
  const retired = retiredByCapability.get(match[1]) ?? new Set();
  for (const requirement of retiredRequirements(await read(relative(file)))) retired.add(requirement);
  retiredByCapability.set(match[1], retired);
}

let requirements = 0;
let scenarios = 0;
let tasks = 0;
let completedTasks = 0;
for (const change of changes.values()) {
  const status = change.status === undefined ? 'planned' : change.status;
  const activePath = `openspec/changes/${change.id}`;
  const matchingArchives = archiveEntries.filter((entry) => entry.isDirectory()
    && /^\d{4}-\d{2}-\d{2}-/.test(entry.name) && entry.name.slice(11) === change.id);
  let base = activePath;
  if (status === 'implemented') {
    const archivePrefix = 'openspec/changes/archive/';
    if (typeof change.archivePath !== 'string'
      || !change.archivePath.startsWith(archivePrefix)
      || !/^\d{4}-\d{2}-\d{2}-[a-z][a-z0-9-]*$/.test(change.archivePath.slice(archivePrefix.length))
      || change.archivePath.slice(archivePrefix.length + 11) !== change.id) {
      fail(`${change.id}: implemented change requires archivePath openspec/changes/archive/YYYY-MM-DD-${change.id}`);
      continue;
    }
    base = change.archivePath;
    if (await exists(path.join(root, activePath))) fail(`${change.id}: implemented change still has an active directory`);
    if (matchingArchives.length > 1) fail(`${change.id}: multiple archive directories claim this change`);
  } else if (Object.hasOwn(change, 'archivePath')) {
    fail(`${change.id}: only implemented changes may have archivePath`);
  }
  if (status !== 'implemented' && matchingArchives.length) {
    fail(`${change.id}: active change already has an archive directory`);
  }
  const expected = ['.openspec.yaml', 'proposal.md', 'design.md', 'tasks.md', `specs/${change.capability}/spec.md`];
  let complete = true;
  for (const artifact of expected) {
    if (!(await exists(path.join(root, base, artifact)))?.isFile()) {
      fail(`${base}: missing ${artifact}`);
      complete = false;
    }
  }
  if (!complete) continue;
  const [metadata, proposal, taskText] = await Promise.all([
    read(`${base}/.openspec.yaml`), read(`${base}/proposal.md`),
    read(`${base}/tasks.md`),
  ]);
  if (!/^schema:\s*spec-driven\s*$/m.test(metadata)) fail(`${base}: expected spec-driven schema`);
  if (!/^created:\s*\d{4}-\d{2}-\d{2}\s*$/m.test(metadata)) fail(`${base}: missing creation date`);
  if (!proposal.includes(`\`${change.capability}\``)) fail(`${base}: proposal does not declare its capability`);
  for (const dependency of change.dependencies) {
    if (!proposal.includes(dependency)) fail(`${base}: proposal omits prerequisite ${dependency}`);
  }
  // A change may carry deltas for several capabilities, each in its own
  // `specs/<capability>/spec.md`; the declared capability stays mandatory.
  const deltaCapabilities = files
    .filter((file) => relative(file).startsWith(`${base}/specs/`) && file.endsWith('/spec.md'))
    .map((file) => relative(file).slice(`${base}/specs/`.length, -'/spec.md'.length));
  for (const name of deltaCapabilities) {
    if (!/^[a-z][a-z0-9-]*$/.test(name)) fail(`${base}: unexpected capability spec path specs/${name}/spec.md`);
  }
  const deltaSpecs = new Map(await Promise.all(deltaCapabilities.map(async (name) => [
    name, await read(`${base}/specs/${name}/spec.md`),
  ])));
  const taskMatches = [...taskText.matchAll(/^- \[([ xX])\]\s+(\d+\.\d+)\s+(.+)$/gm)];
  if (taskMatches.length === 0) fail(`${base}: no numbered implementation tasks`);
  const taskIds = new Set();
  let changeCompletedTasks = 0;
  for (const match of taskMatches) {
    if (taskIds.has(match[2])) fail(`${base}: duplicate task ${match[2]}`);
    taskIds.add(match[2]);
    tasks++;
    if (match[1] !== ' ') {
      completedTasks++;
      changeCompletedTasks++;
    } else if (status === 'implemented') {
      fail(`${base}: implemented change has unfinished task ${match[2]}`);
    }
  }
  if (status === 'in_progress' && taskMatches.length > 0
    && changeCompletedTasks === taskMatches.length
    && !/^\s*[-*+] \[ \]\s+/m.test(taskText)) {
    fail(`${base}: in_progress change has 100% tasks checked [x] without archival; archive the change and populate its baseline`);
  }
  if (status === 'implemented') {
    for (const [capability, deltaSpec] of deltaSpecs) {
      const baselinePath = `openspec/specs/${capability}/spec.md`;
      if (!(await exists(path.join(root, baselinePath)))?.isFile()) {
        fail(`${change.id}: implemented change has no baseline ${baselinePath}`);
        continue;
      }
      const baseline = await read(baselinePath);
      if (!/^### Requirement:/m.test(baseline) || !/^#### Scenario:/m.test(baseline)) {
        fail(`${baselinePath}: implemented baseline must contain requirements and scenarios`);
      }
      const baselineRequirements = new Set([...baseline.matchAll(/^### Requirement:\s*(.+)$/gm)].map((match) => match[1]));
      const retired = retiredByCapability.get(capability) ?? new Set();
      for (const requirement of archivedRequirements(deltaSpec)) {
        if (!baselineRequirements.has(requirement) && !retired.has(requirement)) {
          fail(`${baselinePath}: missing archived requirement ${requirement}`);
        }
      }
    }
  }
  for (const deltaSpec of deltaSpecs.values()) {
    requirements += [...deltaSpec.matchAll(/^### Requirement:/gm)].length;
    scenarios += [...deltaSpec.matchAll(/^#### Scenario:/gm)].length;
  }
}

if (plan.state === 'proposal-only') {
  if (completedTasks) fail(`Proposal-only plan contains ${completedTasks} completed implementation tasks`);
  const baselines = files.filter((file) => /^openspec\/specs\/.+\/spec\.md$/.test(relative(file))
    && !optionalBaselines.has(relative(file)));
  if (baselines.length) fail('Proposal-only plan unexpectedly contains implemented baseline specs');
}

if (errors.length) {
  for (const error of errors) console.error(`ERROR: ${error}`);
  process.exitCode = 1;
} else {
  console.log(`Documentation checks passed: ${markdownFiles.length} Markdown files, ${links} local links.`);
  console.log(`Plan: ${changes.size} changes, ${capabilities.size} capabilities, acyclic dependencies.`);
  console.log(`Optional experiments: ${optionalPlanning.optional.size}.`);
  console.log(`Specifications: ${requirements} requirements, ${scenarios} scenarios, ${tasks} tasks (${completedTasks} completed).`);
}
