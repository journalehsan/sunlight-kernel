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


def correction(offset, previous, detour):
    if abs(offset) == 1 and offset == -previous:
        return offset * detour
    return max(-16, min(16, int(offset / 1.5))) or (1 if offset > 0 else -1)


class Resize(Scene):
    def button(self, down):
        self.request("human-monitor-command", {"command-line": f"mouse_button {int(down)}"})
        self.record("button", down=down)
        time.sleep(.8)

    def commits(self):
        return re.findall(r"\[CUBE\] commit id=(\d+) gen=(\d+) epoch=(\d+) handle=(\d+) seq=(\d+) old=\d+x\d+ size=(\d+)x(\d+)", self.read())

    def resize_target(self, target, window, width, height, seen):
        deadline = time.monotonic()+6.4
        previous = [0, 0]
        detour = [3, 3]
        awaiting = None
        while time.monotonic() < deadline:
            pos = self.pointer()
            rows = self.commits()[seen:]
            row = next((row for row in reversed(rows) if row[0] == window), None)
            if pos == target and row and tuple(map(int, row[-2:])) == (width, height):
                return row
            offsets = [goal-actual for goal, actual in zip(target, pos)]
            if pos != awaiting and any(offsets):
                pending = []
                for index, offset in enumerate(offsets):
                    if not offset:
                        continue
                    value = correction(offset, previous[index], detour[index])
                    if abs(offset) == 1:
                        if pending:
                            continue
                        if abs(value) > 1:
                            detour[index] = 3 + (detour[index]-2) % 6
                    previous[index] = offset
                    pending.append(dict(type="rel", data=dict(axis="xy"[index], value=value)))
                    if abs(offset) == 1:
                        break
                self.request("input-send-event", {"events": pending})
                self.record("resize-input", before=pos, target=target, events=pending, window=window)
                awaiting = pos
            else:
                time.sleep(.03)
        raise RuntimeError(f"missed {width}x{height}: {self.commits()[-4:]} target={target} pos={pos}")

    def drag_size(self, origin, old, sizes, window, edge="corner", prefix=""):
        right, bottom = origin[0]+old[0]+2, origin[1]+old[1]+25
        if edge == "right":
            grip = (right-3, origin[1]+old[1]//2)
        elif edge == "bottom":
            grip = (origin[0]+old[0]//2, bottom-3)
        else:
            grip = (right-5, bottom-4)
        self.move(*grip)
        start = self.pointer()
        self.record("resize-grip", origin=origin, start=start, right=right, bottom=bottom,
                    edge=edge, window=window, old=old)
        require({
            "corner": right-10 <= start[0] < right and bottom-6 <= start[1] < bottom,
            "right": right-6 <= start[0] < right and origin[1]+24 <= start[1] < bottom-6,
            "bottom": bottom-6 <= start[1] < bottom and origin[0]+10 <= start[0] < right-10,
        }[edge], f"pointer outside {edge} resize hit area")
        self.button(True)
        try:
            for width, height in sizes:
                target = (start[0]+width-old[0], start[1]+height-old[1])
                seen = len(self.commits())
                self.move(*target)
                row = self.resize_target(target, window, width, height, seen)
                self.record("commit", row=row, target=target)
                self.motion(origin, width, height, f"{prefix}{width}x{height}")
            if args.stress and sizes == SIZES:
                self.primary = window
                self.stress(origin)
        finally:
            self.button(False)
        last = [row for row in self.commits() if row[0] == window][-1]
        require(tuple(map(int, last[-2:])) == sizes[-1], f"geometry changed after release: {last}")
        self.record("resize-released", row=last, target=target)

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
        self.drag_size(second,(320,320),[(420,265)],self.window_id())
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
        self.primary = self.window_id()
        self.drag_size(origin,(320,320),SIZES,self.primary)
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

    def window_id(self):
        return re.findall(r"\[CUBE\] open id=(\d+)", self.read())[-1]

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

