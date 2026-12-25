"""Synthetic bodies for the routing settings page. Invented accounts and quota, real shapes."""
import json,copy,math
EXP=.35
M={ # id: name, plan, iq, eq, relative cost, variants
"anthropic/claude-opus-5-6":("Claude Opus 5.6","anthropic",2300,2273,.40),
"openai/gpt-6.3-astra":("GPT-6.3 Astra","openai",2198,1920,.65),
"openai/gpt-6.2-sol":("GPT-6.2 Sol","openai",1970,1660,.16),
"openai/gpt-6.1-terra":("GPT-6.1 Terra","openai",1678,1629,.08),
"xai/grok-4.7":("Grok 4.7","xai",1623,1610,.07),
"openai/gpt-6-luna":("GPT-6 Luna","openai",1515,1555,.025),
"openai-platform/gpt-6.2-sol":("GPT-6.2 Sol","openai-platform",1970,1660,None),
"example/new-model":("New Model","openai",None,None,None)}
T=[("head","Fonso chats","striatum","chat"),("example.untitled",None,"example","automatic"),("prefrontal.mason","Delegated work","prefrontal","automatic"),("prefrontal.sidekick","Quick lookups","prefrontal","automatic"),
("prefrontal.athena","Research","prefrontal","panel"),("magic-context.summary","Chat summaries","magic-context","order")]
JOBS={"prefrontal.mason":{30:2,45:36,50:28,55:55,60:55,65:30,70:302,75:87,80:115,85:114,90:16,95:12},"prefrontal.sidekick":{},"example.untitled":{}}
PLAN={"anthropic":("Claude plan","Anthropic","subscription",[("acct-claude-1","Personal",22),("acct-claude-2","Work",100)]),
"openai":("ChatGPT plan","OpenAI","subscription",[("acct-openai-1","Personal",51),("acct-openai-2","Work",70)]),
"xai":("SuperGrok plan","xAI","subscription",[("acct-xai-1","Personal",100)]),
"openai-platform":("OpenAI API key","OpenAI","pay_per_token",[("apikey:openai:example","API key",None)])}
base={"generation":17,"digest":"sha256:"+"1"*64}
cat={"state":"ready","id":"catalog-example-1","version":"1040"}
rules={("anthropic","prefrontal.sidekick"):"never",("anthropic/claude-opus-5-6","prefrontal.mason"):"automatic",("anthropic/claude-opus-5-6","prefrontal.athena"):"automatic",
("openai/gpt-6.3-astra","prefrontal.mason"):"named",("openai/gpt-6.3-astra","prefrontal.sidekick"):"never",("openai/gpt-6-luna","prefrontal.mason"):"never",("openai/gpt-6.2-sol","prefrontal.athena"):"never"}
planrule={"anthropic":"named","openai":"automatic","xai":"automatic","openai-platform":"named"}
def setting(v,frm="built_in",opts=None,locked=None,**k):
    o={"value":v,"source":{"from":frm,**k}}
    if opts: o["options"]=opts
    o["locked"]=locked; return o
class S:
    def __init__(s,top=None,r=None,tops="built_in"): s.top=top; s.r={**rules,**(r or {})}; s.tops=tops
    def cell(s,m,t):
        if t=="head": return ("named",{"from":"built_in"})
        if (m,t) in s.r: return s.r[m,t],{"from":"own"}
        p=M[m][1]
        if (p,t) in s.r: return s.r[p,t],{"from":"plan","id":p}
        return planrule[p],({"from":"built_in"} if p=="openai-platform" else {"from":"plan","id":p})
    def autos(s,t): return [m for m in M if s.cell(m,t)[0]=="automatic" and M[m][2]]
    def scale(s,t):
        a=s.autos(t); st=max([M[m][2] for m in a] or [0]); return (min(s.top,st) if s.top else st, max([M[m][3] for m in a] or [0]))
    def reach(s,m,t):
        if M[m][2] is None: return None
        iq,eq=s.scale(t); f=lambda x,ref:int(100*min(1,x/.95/ref)**(1/EXP)) if ref else 100
        return {"iq":f(M[m][2],iq),"eq":f(M[m][3],eq)}
    def usable(s,m,out=()): p=M[m][1]; return p not in out and any(a[2] is None or a[2]<100 for a in PLAN[p][3])
    def cost(s,m,t,iq):
        lvl=100*min(1,M[m][2]/s.scale(t)[0])**(1/EXP); over=lvl-iq-25; return M[m][4]*(min(20,1.5**(over/5)) if over>0 else 1)
    def ranked(s,t,iq,eq=0,out=()):
        g=[m for m in s.autos(t) if s.reach(m,t)["iq"]>=iq and s.reach(m,t)["eq"]>=eq and s.usable(m,out)]
        return sorted(g,key=lambda m:s.cost(m,t,iq))
    def pick(s,t,iq,eq=0,out=()): g=s.ranked(t,iq,eq,out); return g[0] if g else None
    def mix(s,t):
        h=JOBS[t]; n=sum(h.values()); c={}
        for iq,k in h.items(): c[s.pick(t,iq)]=c.get(s.pick(t,iq),0)+k
        pc=lambda k:round(100*k/n,1) if n else 0
        bad=c.pop(None,0)
        return [{"model":m,"jobs":k,"percent":pc(k)} for m,k in sorted(c.items(),key=lambda x:-x[1])],{"jobs":bad,"percent":pc(bad)}
    def ranges(s,t):
        o=[]
        for iq in range(101):
            p=s.pick(t,iq)
            if o and o[-1]["model"]==p: o[-1]["to_iq"]=iq
            else: o.append({"from_iq":iq,"to_iq":iq,"model":p})
        return o
def order(vals): 
    st={"google/antigravity-claude-sonnet-5-5:high":("unavailable","no_sign_in"),"openai/gpt-6.2-sol:high":("ready",None),"example/retired-model:high":("unavailable","retired")}
    return [{"value":v,"model":v.rsplit(":",1)[0],"variant":v.rsplit(":",1)[1],"state":st.get(v,("ready",None))[0],"reason":st.get(v,("ready",None))[1]} for v in vals]
def notices(s,t="prefrontal.mason",m="anthropic/claude-opus-5-6"):
    share=lambda x:next(((r["jobs"],r["percent"]) for r in x.mix(t)[0] if r["model"]==m),(0,0))
    n,p=share(s)
    if not n: return []
    o={"code":"one_account_left","task":t,"from_iq":next(r["from_iq"] for r in s.ranges(t) if r["model"]==m),"jobs":n,"percent":p,
       "account":{"plan":"anthropic","account_id":"acct-claude-1","label":"Personal"}}
    if p>=10 and s.top is None: o["suggestion"]={"change":{"kind":"quality_scale","top_score":2189},"percent_after":share(S(2189))[1]}
    return [o]
def page(s,edits,changes):
    tasks=[]
    for t,title,mod,kind in T:
        row={"id":t,"title":title,"module":mod,"choice":setting(kind,"own" if kind=="order" else "built_in",["automatic","order"] if kind in("automatic","order") else None,
              {"chat":"chosen_in_chat","panel":"no_choice"}.get(kind)),
             "jobs":None,"mix":None,"refused":None,"ranges":[],"order":{"source":{"from":"own" if kind=="order" else "built_in"},"locked":None,"entries":[]},
             "below_bar":setting("refuse" if t=="prefrontal.mason" else "best_effort","own" if t=="prefrontal.mason" else "built_in",["refuse","best_effort"]),
             "speed":setting("standard","built_in",["standard","fast"]),"panels":None,"children":[]}
        if kind=="automatic":
            row["mix"],row["refused"]=s.mix(t); row["jobs"]={"days":14,"total":sum(JOBS[t].values())}; row["ranges"]=s.ranges(t)
        if kind=="order": row["order"]["entries"]=order(["google/antigravity-claude-sonnet-5-5:high","openai/gpt-6.2-sol:high","example/retired-model:high"])
        if kind=="panel": row["panels"]=[{"class":"audit","wanted":{**setting(3),"min":1,"max":8},"seats":[{"model":"anthropic/claude-opus-5-6","variant":"xhigh"},{"model":"openai/gpt-6.3-astra","variant":"xhigh"}],"missing":"diversity_unmeetable"}]
        if t=="head": row["below_bar"]=row["speed"]=None
        tasks.append(row)
    plans=[{"id":p,"name":n,"maker":mk,"billing":b,"accounts":[{"account_id":i,"label":l,"used_percent":u,"window":"weekly" if u is not None else None,"resets_at_ms":1798200000000 if u is not None else None,"state":"out_of_quota" if u==100 else "ready"} for i,l,u in ac],
        "keep_free_percent":{**setting(30 if p=="anthropic" else 0,"own" if p=="anthropic" else "all"),"min":0,"max":100} if b=="subscription" else None,"strategy":setting("sticky","all",["sticky","round_robin","hybrid","ordered"]),
        "account_order":{"source":{"from":"built_in"},"locked":None,"account_ids":[]},"paid_automatic":setting(False,"built_in",[False,True]) if b!="subscription" else None,
        "tasks":{t:{"state":s.r.get((p,t),"named" if t=="head" else planrule[p]),"source":{"from":"own"} if (p,t) in s.r else {"from":"built_in"},"locked":None} for t,*_ in T}} for p,(n,mk,b,ac) in PLAN.items()]
    models=[{"id":m,"name":n,"plan":p,"scores":{"iq":iq,"eq":eq} if iq else None,"variants":["low","medium","high","xhigh"],
        "tasks":{t:{"state":s.cell(m,t)[0],"source":s.cell(m,t)[1],"locked":None,"reach":s.reach(m,t) if k!="chat" else None,"fixed":None if iq or k=="chat" else "no_score"} for t,_,_,k in T}} for m,(n,p,iq,eq,_) in M.items()]
    for m,n,p,fx in [("google/antigravity-claude-sonnet-5-5","Claude Sonnet 5.5","google","no_sign_in"),("example/retired-model",None,"example","retired")]:
        models.append({"id":m,"name":n,"plan":p,"scores":None,"variants":[],"tasks":{t:{"state":"named","source":{"from":"built_in"},"locked":None,"reach":None,"fixed":fx} for t,*_ in T}})
    return {"base":base,"edits":edits,"catalog":cat,"quality_scale":{"top_score":{**setting(s.top,s.tops),"min":1500,"max":2300},"strongest_score":2300,"marks":[{"model":m,"score":v[2]} for m,v in M.items() if v[2] and v[1]!="openai-platform"]},
            "tasks":tasks,"plans":plans,"models":models,"notices":notices(s),"changes":changes}
def snap(s,t): m,r=s.mix(t); return {"mix":m,"refused":r,"ranges":s.ranges(t)}
def w(n,o): open(n,"w").write(json.dumps(o,indent=1)+"\n")
a=S(); empty={"complete":True,"unknown":[],"tasks":[],"panels":[],"chat":{"added":[],"removed":[]},"rules":[],"other":[],"warnings":[]}
w("page.request.json",{"method":"route.settings_page","params":{}}); w("page.reply.json",page(a,[],None))
ed=[{"module_id":"striatum","layer":"user","path":"/quality_at_100","set":2189},{"module_id":"striatum","layer":"user","path":"/models/openai~1gpt-6.1-terra/not_for","set":["prefrontal.mason"]}]
b=S(2189,{("openai/gpt-6.1-terra","prefrontal.mason"):"never"},"own")
w("page-change.request.json",{"method":"route.settings_page","params":{"base":base,"edits":ed[:1],"change":{"kind":"rule","target":{"model":"openai/gpt-6.1-terra"},"task":"prefrontal.mason","state":"never"}}})
ch=copy.deepcopy(empty); ch["tasks"]=[{"id":"prefrontal.mason","before":snap(a,"prefrontal.mason"),"after":snap(b,"prefrontal.mason")}]
ch["rules"]=[{"kind":"quality_scale","before":None,"after":2189},{"kind":"rule","target":{"model":"openai/gpt-6.1-terra"},"task":"prefrontal.mason","before":"automatic","after":"never"}]
ch["warnings"]=[{"code":"one_account_left","task":"prefrontal.mason","from_iq":next(r["from_iq"] for r in b.ranges("prefrontal.mason") if r["model"]=="anthropic/claude-opus-5-6")}]
w("page-change.reply.json",page(b,ed,ch))
def sim(s,edits,t,iq,eq,out=()):
    g=s.ranked(t,iq,eq,out); leg=[]; cells=[]
    for e in range(0,101,5):
        row=[]
        for i in range(0,101,5):
            p=s.pick(t,i,e,out)
            if p and p not in leg: leg.append(p)
            row.append(leg.index(p) if p else None)
        cells.append(row)
    cs={m:s.cost(m,t,iq) for m in s.autos(t)}; top=max(cs.values()); ref=s.scale(t)[0]
    c=[{"model":m,"iq":{"ok":s.reach(m,t)["iq"]>=iq,"reach":s.reach(m,t)["iq"]},"eq":{"ok":s.reach(m,t)["eq"]>=eq,"reach":s.reach(m,t)["eq"]},"quota":{"ok":s.usable(m,out),"reason":None if s.usable(m,out) else ("simulated" if M[m][1] in out else "quota_exhausted")},
        "cost_share":round(cs[m]/top,2),"stronger_than_needed":100*min(1,M[m][2]/ref)**(1/EXP)-iq>25} for m in sorted(cs,key=lambda m:cs[m])]
    pick=g[0] if g else None
    return {"base":base,"catalog":cat,"applies":{"iq":True,"eq":True},"pick":{"model":pick,"variant":"xhigh","plan":M[pick][1],"account":{"account_id":PLAN[M[pick][1]][3][0][0],"label":PLAN[M[pick][1]][3][0][1]},"billing":PLAN[M[pick][1]][2],"why":"cheapest_good_enough"} if pick else None,
      "refused":None if pick else {"code":"out_of_quota"},"next":[{"model":m} for m in g[1:3]],"seats":None,"candidates":c,"map":{"iq":list(range(0,101,5)),"eq":list(range(0,101,5)),"models":leg,"cells":cells}}
rq=lambda **k:{"method":"route.settings_simulate","params":{"base":base,"edits":[],"task":"prefrontal.mason",**k}}
w("simulate.request.json",rq(iq=70,eq=20)); w("simulate.reply.json",sim(a,[],"prefrontal.mason",70,20))
w("simulate-out-of-quota.request.json",rq(iq=90,eq=20,out_of_quota=["anthropic"])); w("simulate-out-of-quota.reply.json",sim(a,[],"prefrontal.mason",90,20,("anthropic",)))
w("stale.error.json",{"code":"settings_changed","message":"The settings changed after this page was loaded.","detail":{"base":{"generation":18,"digest":"sha256:"+"2"*64}}})
w("invalid-change.error.json",{"code":"invalid_change","message":"This change can't be made here.","detail":{"reason":"model_not_available_for_task"}})
wd=copy.deepcopy(page(a,[],None)); wd["catalog"]={"state":"withdrawn","id":"catalog-example-1","version":"1040"}
for t in wd["tasks"]:
    t["mix"]=t["refused"]=None; t["ranges"]=[]
    for p in t["panels"] or []: p["seats"]=[]; p["missing"]="catalog_withdrawn"
for m in wd["models"]:
    m["scores"]=None
    for c in m["tasks"].values(): c["reach"]=None
wd["notices"]=[]; wd["quality_scale"]["strongest_score"]=None; wd["quality_scale"]["marks"]=[]; wd["quality_scale"]["top_score"]["locked"]="catalog_unavailable"
w("page-withdrawn.reply.json",wd)
