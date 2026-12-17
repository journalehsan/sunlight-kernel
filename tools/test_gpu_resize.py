"""Native corner drag and VirGL readback gate; never inject window geometry."""
import argparse
import json
from pathlib import Path
import re
import time
from PIL import ImageChops
from test_gpu_cube_overlap import Scene, require
from test_gpu_cube import observe

SIZES = [(160,120),(240,240),(320,320),(480,320),(320,480),(640,480),
         (800,600),(960,540),(513,377)]


class Resize(Scene):
    def button(self, down):
        self.request("human-monitor-command", {"command-line": f"mouse_button {int(down)}"})
        time.sleep(.8)

    def commits(self):
        return re.findall(r"\[CUBE\] commit id=(\d+) gen=(\d+) epoch=(\d+) handle=(\d+) seq=(\d+) old=\d+x\d+ size=(\d+)x(\d+)", self.read())

    def drag_size(self, origin, old, sizes):
        start = self.move(origin[0]+old[0]-2, origin[1]+old[1]+21)
        right, bottom = origin[0]+old[0]+2, origin[1]+old[1]+25
        if not (right-10 <= start[0] < right and bottom-6 <= start[1] < bottom):
            start = self.move(right-5, bottom-3)
        self.record("resize-grip", origin=origin, start=start, right=right, bottom=bottom)
        require(right-10 <= start[0] < right and bottom-6 <= start[1] < bottom,
                "pointer outside bottom-right resize hit area")
        self.button(True)
        for width,height in sizes:
            target = (start[0]+width-old[0], start[1]+height-old[1])
            self.move(*target)
            deadline = time.monotonic()+6.4
            attempt = 0
            while time.monotonic()<deadline:
                attempt += 1
                rows = self.commits()
                if rows and tuple(map(int,rows[-1][-2:])) == (width,height):
                    break
                pos = self.pointer()
                for axis,delta in zip("xy",[a-b for a,b in zip(target,pos)]):
                    if delta:
                        self.request("input-send-event", {"events":[dict(type="rel",data=dict(axis=axis,value=(1 if delta>0 else -1)*(4 if attempt%7==0 and abs(delta)==1 else max(1,min(12,int(abs(delta)/1.4))))))]})
                time.sleep(.09)
            else:
                raise RuntimeError(f"missed {width}x{height}: {rows[-4:]} target={target} pos={pos}")
            self.record("commit", row=rows[-1], target=target)
            self.motion(origin,width,height,f"{width}x{height}")
        if args.stress and sizes == SIZES:
            self.primary=self.commits()[-1][0]
            self.stress(origin)
        self.button(False)

    def motion(self, origin, width, height, name):
        left, top = origin[0]+1, origin[1]+24
        box = (left,top,left+width,top+height)
        first = self.screen()
        first.save(self.out/f"{name}-a.png")
        time.sleep(.45)
        last = self.screen()
        last.save(self.out/f"{name}-b.png")
        diff = ImageChops.difference(first.crop(box),last.crop(box))
        require(sum(diff.convert("L").histogram()[10:]) > min(width,height)**2*.02,"no motion")
        for frame in (first,last):
            colors = dict((color,n) for n,color in frame.crop(box).getcolors(width*height))
            require(colors.get((10,18,36),0)>width*height*.12,"missing clear")
            require(colors.get((171,104,255),0)>min(width,height)**2*.01,"missing top")

    def stress(self, origin):
        for step in range(100):
            previous=[row for row in self.commits() if row[0]==self.primary][-1]
            count=len(self.commits())
            delta=12 if step%2==0 else -12
            start=self.pointer()
            deadline=time.monotonic()+6.4
            self.request("input-send-event",{"events":[dict(type="rel",data=dict(axis=axis,value=delta)) for axis in "xy"]})
            while len(rows:=self.commits())<=count:
                require(time.monotonic()<deadline,"missing full commit")
                time.sleep(.03)
            current=rows[-1]
            require(current[0]==self.primary and int(current[1])==int(previous[1])+1,"wrong generation")
            require(all((int(b)-int(a))*delta>0 for a,b in zip(previous[-2:],current[-2:])), "direction")
            self.record("alternate", step=step,row=current,start=start,end=self.pointer())
        if tuple(map(int,current[-2:]))!=(513,377):
            raise RuntimeError(f"return to odd size: {current}")

    def overlap(self, origin):
        self.key("ctrl","alt","shift","g")
        self.wait("[CUBE] open",2,6)
        self.record("overlap-open", commits=len(self.commits()), pointer=self.pointer())
        second=self.active(self.center)
        self.drag_size(second,(320,320),[(420,265)])
        self.screen().save(self.out/"overlap.png")
        self.key("ctrl","alt","shift","g")
        self.wait("[CUBE] closed",1,5)
        self.motion(origin,513,377,"restored")

    def sustain(self, origin):
        start = self.frames()
        deadline = time.monotonic()+240
        for checkpoint in range(400,2001,400):
            while self.frames()-start < checkpoint:
                require(time.monotonic()<deadline,"240 s observation budget")
                time.sleep(.5)
            self.move(910 if checkpoint%800 else 960,200)
            self.motion(origin,513,377,f"sustain-{checkpoint}")
            require(time.monotonic()<deadline,"240 s observation budget")
            self.record("sustain", checkpoint=checkpoint, fences=self.frames()-start)

    def faults(self,origin):
        self.move(origin[0]+318,origin[1]+341)
        self.button(True)
        for probe in range(1,5):
            self.key("ctrl","alt",str(probe))
            self.wait(f"armed probe={probe}",timeout=5)
            before=len(self.commits())
            position = self.pointer()
            moved = self.move(position[0] + 12, position[1])
            self.record("fault-motion", probe=probe, start=position, end=moved)
            require(moved[0] > position[0], "no resize motion after arming probe")
            self.wait(f"probe={probe} pending",timeout=5)
            if probe==4:
                self.wait("[CUBE] closed",1,5)
                break
            if probe==3:
                self.wait("test exit with outstanding resize draw",timeout=5)
                self.wait("[GPU-COMP] registered ready",3,90)
            self.wait("[CUBE] commit",before+1,6.4)
            row=self.commits()[-1]
            require(int(row[1])==probe+1,"generation rollback")
            if probe==3:
                require(row[2]!=self.commits()[-2][2],"restart epoch")
            self.motion(origin,int(row[-2]),int(row[-1]),f"recovery-{probe}")
        self.button(False)
        observe(self.out,"closed1",self.size)

    def exercise_resize(self):
        self.wait("[TTY]  Login screen ready", timeout=180)
        time.sleep(3)
        self.key("ret")
        self.type("root\n")
        for marker in ["[SESSION] switched to F2 GraphicalDesktop","[DISPLAY] gpu_set_scanout OK",
                       "[GPU-COMP] registered ready","[DISPLAY] cursor_mode=software",
                       "[VORTEX] wallpaper decode ok"]:
            self.wait(marker)
        self.size = tuple(map(int,re.search(r"compositor size (\d+)x(\d+)",self.read()).groups()))
        self.center = tuple((axis-320)//2 for axis in self.size)
        self.close_target = (self.center[0]+308,self.center[1]+12)
        observe(self.out,"closed0",self.size)
        origin = self.cube(1)
        origin = self.drag(origin,(115,90))
        if args.faults:
            self.faults(origin)
            if getattr(args, "settlement", False):
                self.shutdown()
            return
        self.drag_size(origin,(320,320),SIZES)
        self.primary=self.commits()[-1][0]
        if args.sustained:
            self.sustain(origin)
        if args.stress or args.overlap:
            self.overlap(origin)
        extra = int(args.stress or args.overlap)
        self.close_cube(1 + extra)
        observe(self.out,"closed1",self.size)
        self.cube(2 + extra)
        self.close_cube(2 + extra)
        observe(self.out,"closed2",self.size)
        self.shutdown()

    def shutdown(self):
        self.switch("f1")
        time.sleep(1)
        self.type("root")
        self.key("tab")
        self.key("spc")
        self.key("ret")
        self.wait("[TTY]  Built-in shell ready")
        self.type("shutdown\n")
        self.wait("[ACPI] Writing S5",timeout=20)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("iso",type=Path)
    parser.add_argument("out",type=Path)
    parser.add_argument("--faults",action="store_true")
    parser.add_argument("--stress",action="store_true")
    parser.add_argument("--overlap", action="store_true")
    parser.add_argument("--sustained",action="store_true")
    parser.add_argument("--settlement", action="store_true")
    parser.add_argument("--ovmf",action="store_true")
    parser.add_argument("--cpus",type=int,default=2,choices=(1,2,4))
    args=parser.parse_args()
    args.out.mkdir(parents=True,exist_ok=False)
    guest=Resize(args.iso,args.out,offline=True,gpu_trace=True,rendernode="/dev/dri/renderD128",
                 optical_firmware=None if args.ovmf else False,q35_dvd=args.ovmf,vnc_capture=True,cpus=args.cpus)
    result={"status":"FAIL"}
    try:
        guest.exercise_resize()
        if args.faults:
            require("front-allocation-test" in guest.read() and "disconnect-test" in guest.read(),"missing fault")
            if args.settlement:
                from gpu_comp_settlement import reconcile
                ledger = reconcile(guest.read(), (args.out / "gpu.trace").read_text())
                (args.out / "settlement.json").write_text(json.dumps(ledger, indent=2))
                require(ledger["status"] == "PASS" and ledger["recovered"], "restart settlement")
            result["status"]="PASS"
            raise SystemExit(0)
        require("frame failed" not in guest.read(),"frame failure")
        blocks=(args.out/"gpu.trace").read_text().split("cmd_ctx_create ctx 0x1, name cube")[1:]
        totals=re.findall(r"rendered=(\d+) draw_ms=\d+ presented=(\d+)",guest.read())
        require(len(totals)==(3 if args.stress or args.overlap else 2) and all(a==b for a,b in totals),"delivery")
        require(sum(int(row[0]) for row in totals)==len(blocks),"context count")
        counts={}
        for block in blocks:
            dims=re.search(r"cmd_res_create_3d res 0x4, fmt 0x1, w (\d+), h (\d+)",block).groups()
            key="x".join(dims)
            counts[key]=counts.get(key,0)+1
            offset=0
            for marker in (f"cmd_res_create_3d res 0x5, fmt 0x12, w {dims[0]}, h {dims[1]}",
                           "cmd_ctx_submit","cmd_res_xfer_fromh_3d","fence_resp",
                           "cmd_res_unref res 0x7","cmd_res_unref res 0x6","cmd_res_unref res 0x5",
                           "cmd_res_back_detach res 0x4","cmd_res_unref res 0x4","cmd_ctx_destroy",
                           "cmd_res_xfer_toh_2d res 0x1","cmd_res_flush res 0x1"):
                offset=block.index(marker,offset)+len(marker)
        result["frames"]=len(blocks)
        result["sizes"]=counts
        require(all(counts.get(f"{width}x{height}",0)>1 for width,height in SIZES),"missing target")
        if args.settlement:
            from gpu_comp_settlement import reconcile
            ledger = reconcile(guest.read(), (args.out / "gpu.trace").read_text())
            (args.out / "settlement.json").write_text(json.dumps(ledger, indent=2))
            require(ledger["status"] == "PASS", "desktop settlement")
        result["status"]="PASS"
    except Exception as error:
        result["error"]=str(error)
        if hasattr(guest,"last"):
            guest.last.save(args.out/"failure.png")
        raise
    finally:
        guest.close()
        (args.out/"result.json").write_text(json.dumps(result,indent=2))

